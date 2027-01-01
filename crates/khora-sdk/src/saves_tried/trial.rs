// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The trial itself: the game opened without a window, its save loaded, each zone left opened.

use std::io::Write;
use std::path::Path;

use anyhow::{bail, Context, Result};
use khora_core::scene::SceneFile;
use khora_data::scene::SaveFile;
use khora_io::asset::pack_key::stamped_pack_key;
use khora_io::asset::signing::PackKey;
use khora_io::zones::ZoneStage;

use super::{TriedSave, TRY_SAVE_VAR};
use crate::engine::EngineBootstrap;
use crate::game_assets::{is_packed, open_game_assets_with};
use crate::game_seal::GameSeal;
use crate::traits::EngineApp;
use crate::GameWorld;

/// Tries the old save the running game is asked to, on its standard output; `None` when it is not.
pub(crate) fn answer_if_asked<A: EngineApp>() -> Option<Result<()>> {
    let save = std::env::var_os(TRY_SAVE_VAR)?;
    let exe = std::env::current_exe().context("the game cannot find its own folder");
    Some(exe.and_then(|exe| {
        let exe_dir = exe.parent().context("the game is in no folder")?;
        // Not locked: a section or a component of the game may print.
        let out = &mut std::io::stdout();
        try_save::<A>(exe_dir, stamped_pack_key(), Path::new(&save), out)
    }))
}

/// Tries the save at `path` with the game `A` packed in `exe_dir`, and tells `out` what it says.
///
/// A save that does not load is told as refused.
///
/// # Errors
///
/// When the game's pack does not open with `pack_key`, or `out` cannot be written.
pub(crate) fn try_save<A: EngineApp>(
    exe_dir: &Path,
    pack_key: Option<PackKey>,
    path: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    if !is_packed(exe_dir) {
        bail!(
            "only a built game tries an old save: {} holds no pack",
            exe_dir.display()
        );
    }
    let mut runtime = crate::winit_adapters::engine_runtime();
    open_game_assets_with::<A>(&mut runtime, exe_dir, pack_key)?;
    let seal = GameSeal::new(exe_dir, pack_key);
    // Held to the end: the world reads its levels and its stamps through it.
    let (mut world, _runtime) = EngineBootstrap::begin_to_load(A::new(), runtime, &seal);
    let name = path.file_name().unwrap_or_default();
    let mut tried = TriedSave {
        name: name.to_string_lossy().into_owned(),
        ..TriedSave::default()
    };
    tried.refused = load(&mut world, path, &mut tried).err();
    tried.write_to(out)?;
    Ok(())
}

/// Loads the save at `path` into `world`, opens each zone it left, and notes in `tried` what they said.
///
/// # Errors
///
/// Why the save does not load, or which zones do not open.
fn load(world: &mut GameWorld, path: &Path, tried: &mut TriedSave) -> Result<(), String> {
    let save = crate::read_save(path).map_err(|error| error.to_string())?;
    let level = SaveFile::read(&save)
        .map_err(|error| error.to_string())?
        .level;
    let level = match level {
        Some(id) => {
            let bytes = world.levels_read().level(id)?;
            let file = SceneFile::from_bytes(&bytes);
            Some((
                id,
                file.map_err(|error| format!("the level {id}: {error}"))?,
            ))
        }
        None => None,
    };
    let level = level.as_ref().map(|(id, file)| (*id, file));
    let loaded = world.load_game_over(&save, level, &[]);
    let mut said = loaded.map_err(|error| error.to_string())?.entries;

    let mut refused = Vec::new();
    for left in world.zones() {
        if !matches!(left.stage, ZoneStage::Closed { .. }) {
            continue;
        }
        let opened = world.open_zone_as(left.zone, left.level);
        let opened = opened.map_err(|refusal| refusal.to_string());
        let outcome = opened.and_then(|ticket| {
            world.land_now();
            let outcome = world.take_load_outcome(ticket);
            let outcome = outcome.ok_or_else(|| "its opening did not end".to_owned())?;
            outcome.map_err(|error| error.to_string())
        });
        match outcome {
            Ok(report) => said.extend(report.entries),
            Err(why) => refused.push(format!("the zone left of the level {}: {why}", left.level)),
        }
    }
    tried.note(&said);
    match refused.is_empty() {
        true => Ok(()),
        false => Err(refused.join("; ")),
    }
}
