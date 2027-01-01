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

//! What a trial leaves: the build as it was staged, whatever its game did; and the project's word on
//! the saves it refused.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{ensure, Result};

use super::old_saves::{Part, Staged};
use super::TempProject;
use crate::build_game::old_saves::{old_saves_in, try_old_saves, try_those_of};

/// Returns all that is in `folder`, at any depth: the bytes of each file, nothing for the rest.
fn held(folder: &Path) -> Result<BTreeMap<PathBuf, Option<Vec<u8>>>> {
    let mut held = BTreeMap::new();
    let mut next = vec![folder.to_path_buf()];
    while let Some(folder) = next.pop() {
        for one in std::fs::read_dir(folder)? {
            let one = one?;
            if one.file_type()?.is_dir() {
                next.push(one.path());
            }
            held.insert(one.path(), std::fs::read(one.path()).ok());
        }
    }
    Ok(held)
}

/// Fails unless the game playing `part` answers for each save, and the build and the saves are then
/// as they were.
#[track_caller]
fn assert_all_as_it_was_after(part: &str) -> Result<()> {
    let staged = Staged::new(&format!("trial-{part}"))?;
    let before = (held(&staged.dir())?, held(&staged.saves())?);

    let trial = staged.trial(part)?;

    assert_eq!(trial.tried.len(), 2);
    // The second is not judged: it runs where the first left its files.
    assert_eq!(trial.tried[0].refused, None, "{trial:?}");
    assert_eq!((held(&staged.dir())?, held(&staged.saves())?), before);
    Ok(())
}

/// **What a game writes beside itself is not shipped**, files it may not write again among it.
#[test]
fn what_the_game_writes_beside_itself_is_not_shipped() -> Result<()> {
    assert_all_as_it_was_after(Part::KEEPS_FILES)
}

/// **A link the game leaves is removed, never what it leads to.**
#[test]
fn a_link_the_game_leaves_is_removed_and_not_followed() -> Result<()> {
    assert_all_as_it_was_after(Part::LINKS)
}

/// **A file of the build the game writes over, or removes, is shipped as it was built.**
#[test]
fn a_file_the_game_writes_over_or_removes_is_shipped_as_built() -> Result<()> {
    assert_all_as_it_was_after(Part::MEDDLES)
}

/// **A build with a file no one may write again is tried**, and ships it so.
#[test]
fn a_build_with_a_read_only_file_is_tried() -> Result<()> {
    let staged = Staged::new("trial-of-read-only")?;
    let file = staged.dir().join("game.bin");
    let mut may = std::fs::metadata(&file)?.permissions();
    may.set_readonly(true);
    std::fs::set_permissions(&file, may)?;
    let before = held(&staged.dir())?;

    let trial = staged.trial("only answers")?;

    assert!(trial.is_clean(), "{trial:?}");
    assert_eq!(held(&staged.dir())?, before);
    assert!(std::fs::metadata(&file)?.permissions().readonly());
    Ok(())
}

/// **A game that cannot be started is no trial passed**, and leaves nothing in the build either.
#[test]
fn a_game_that_cannot_be_started_is_no_trial_passed() -> Result<()> {
    let staged = Staged::new("trial-no-game")?;
    let before = held(&staged.dir())?;
    let saves = old_saves_in(&staged.saves())?;

    let limit = std::time::Duration::from_secs(5);
    let trial = try_old_saves(&staged.dir(), &saves, limit, |copy| {
        Command::new(copy.join("nobody-built-this"))
    });

    assert!(trial.is_err(), "{trial:?}");
    assert_eq!(held(&staged.dir())?, before);
    Ok(())
}

/// A project with one old save, and a build staged whose game ends without a word of it.
struct Speechless {
    project: TempProject,
    binary: PathBuf,
}

impl Speechless {
    fn new(tag: &str) -> Result<Self> {
        let files: [(&str, &[u8]); 3] = [
            ("dist/data.pack", b"its pack"),
            ("game.rs", b"fn main() {}"),
            ("saves/slot.ksave", b"a save"),
        ];
        let project = TempProject::with(tag, &files)?;
        let name = format!("game{}", std::env::consts::EXE_SUFFIX);
        let binary = project.0.join("dist").join(name);
        let compiled = Command::new("rustc")
            .arg(project.0.join("game.rs"))
            .arg("-o")
            .arg(&binary)
            .status()?;
        ensure!(compiled.success(), "the game compiles: {compiled}");
        Ok(Self { project, binary })
    }

    /// Returns whether its build goes on, its `project.json` being `json`.
    fn goes_on_with(&self, json: &str) -> Result<bool> {
        let root = &self.project.0;
        std::fs::write(root.join("project.json"), json)?;
        let reads = crate::project_vfs::ProjectReads::default();
        let dist = root.join("dist");
        let trial = try_those_of(&reads.guard(root), &self.binary, &dist);
        if let Ok(trial) = &trial {
            let refused = trial.tried.iter().filter(|save| save.refused.is_some());
            assert_eq!(refused.count(), 1, "what lets it through hides nothing");
        }
        Ok(trial.is_ok())
    }
}

/// **Only a plain `true` lets a refused save through**: nothing odd in its place does.
#[test]
fn only_a_plain_true_lets_a_refused_save_through() -> Result<()> {
    let game = Speechless::new("trial-allowed-odd")?;
    for odd in ["false", "null", "1", "\"true\"", "[true]", "{\"is\": true}"] {
        let json = format!("{{ \"allow_refused_saves\": {odd} }}");
        assert!(!game.goes_on_with(&json)?, "{odd}");
    }
    for json in [
        "",
        "[]",
        "{ \"allow_refused_saves\": true",
        "{ \"game\": { \"allow_refused_saves\": true } }",
    ] {
        assert!(!game.goes_on_with(json)?, "{json}");
    }
    assert!(game.goes_on_with("{ \"allow_refused_saves\": true }")?);
    Ok(())
}

/// **A game that cannot be started fails its build though refused saves are let through.**
#[test]
fn a_game_that_cannot_be_started_fails_the_build_that_allows_refused_saves() -> Result<()> {
    let game = Speechless::new("trial-allowed-no-game")?;
    std::fs::remove_file(&game.binary)?;

    assert!(!game.goes_on_with("{ \"allow_refused_saves\": true }")?);
    Ok(())
}
