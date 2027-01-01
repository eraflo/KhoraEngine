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

//! khora-runtime integration tests, compiled as one test binary: the real player, started as a
//! build stages it.

mod what_a_trial_touches;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::Result;
use khora_sdk::prelude::ecs::{Name, Transform};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::saves_tried::{TriedSave, TRY_SAVE_VAR};
use khora_sdk::{GameWorld, PackBuilder, PackSigner, SerializationGoal, SerializationService};

const LEVEL: &str = "scenes/default.kscene";

/// How long the player has to end: a trial of one save takes a second or two.
const PATIENCE: Duration = Duration::from_secs(30);

/// A folder of this test's own, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Result<Self> {
        let root = std::env::temp_dir().join(format!("khora-runtime-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        Ok(Self(root))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes a level under `root/project/assets/`, and in `root/saves/` a game played over it.
fn write_a_level_and_its_save(root: &Path) -> Result<()> {
    let goal = SerializationGoal::EditorInterchange;
    let mut world = GameWorld::new();
    let tree = world.spawn((Transform::identity(), Name::new("Tree")));
    let authored = world.inner_world_mut().mark_authored(tree);
    authored.expect("the tree is the level's");
    let level = SerializationService::new().save_world(world.inner_world(), goal)?;
    let file = root.join("project").join("assets").join(LEVEL);
    std::fs::create_dir_all(file.parent().expect("a folder"))?;
    std::fs::write(file, level.to_bytes())?;
    let mut game = GameWorld::new();
    SerializationService::new().replace_world(&level, game.inner_world_mut())?;
    game.spawn((Transform::identity(), Name::new("Stone")));
    let save = game.save_game(AssetUUID::new_v5(LEVEL), &level, goal)?;
    std::fs::create_dir_all(root.join("saves"))?;
    khora_sdk::write_save(&root.join("saves").join("slot.ksave"), &save)?;
    Ok(())
}

/// Stages the player beside the pack of `root/project/assets/`, signed and stamped; returns it.
fn stage(root: &Path) -> Result<PathBuf> {
    let signer = PackSigner::load_or_create(&root.join("signing"))?;
    let dist = root.join("dist");
    PackBuilder::new(&root.join("project").join("assets"), &dist)
        .with_signer(&signer)
        .build()?;
    let player = dist.join(format!("lantern{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_khora-runtime"), &player)?;
    khora_sdk::stamp_pack_key(&player, &signer.public_key())?;
    Ok(player)
}

/// Returns how `player` ended; `None` when it had not within [`PATIENCE`], and was killed.
fn ended(mut player: Child) -> Result<Option<ExitStatus>> {
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        if let Some(status) = player.try_wait()? {
            return Ok(Some(status));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    player.kill()?;
    player.wait()?;
    Ok(None)
}

/// Returns the last lines the player logged in the file at `path`.
fn last_logged(path: &Path) -> Result<String> {
    let logged = std::fs::read(path)?;
    let logged = String::from_utf8_lossy(&logged);
    let lines: Vec<&str> = logged.lines().collect();
    Ok(lines[lines.len().saturating_sub(30)..].join("\n"))
}

/// Returns the one answer `player`, staged under `root`, gives of the save at `save`.
///
/// What a player keeps goes to `root/home`, never to whoever runs the tests.
#[track_caller]
fn answer(root: &Path, player: &Path, save: &Path) -> Result<TriedSave> {
    let [said, logged] = ["said.txt", "logged.txt"].map(|name| root.join(name));
    let mut command = Command::new(player);
    command
        .current_dir(root.join("dist"))
        .env(TRY_SAVE_VAR, save)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&said)?)
        .stderr(std::fs::File::create(&logged)?);
    for home in [
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_DATA_HOME",
        "KHORA_PROFILES",
    ] {
        command.env(home, root.join("home"));
    }
    let status = ended(command.spawn()?)?;

    let logged = last_logged(&logged)?;
    let status = status.unwrap_or_else(|| panic!("it had not ended by itself:\n{logged}"));
    assert!(status.success(), "{status}:\n{logged}");
    let said = String::from_utf8(std::fs::read(&said)?)?;
    let answers: Vec<TriedSave> = said.lines().filter_map(TriedSave::read).collect();
    let [answer] = &answers[..] else {
        panic!("one save, one answer: {answers:?}\n{logged}");
    };
    Ok(answer.clone())
}

/// **The player a build stages tries an old save and ends by itself**, opening no game.
#[test]
fn the_staged_player_tries_an_old_save_and_ends_by_itself() -> Result<()> {
    let scratch = Scratch::new("old-saves")?;
    let root = &scratch.0;
    write_a_level_and_its_save(root)?;
    let player = stage(root)?;

    let save = answer(root, &player, &root.join("saves").join("slot.ksave"))?;

    let clean = TriedSave {
        name: "slot.ksave".to_owned(),
        ..TriedSave::default()
    };
    assert_eq!(save, clean);
    Ok(())
}
