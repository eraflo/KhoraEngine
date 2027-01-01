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

//! What the real player leaves as it was while it tries old saves: the user's folders, the saves, its own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;

use super::{answer, stage, write_a_level_and_its_save, Scratch};

/// Returns every file under `dir`, with its bytes; none when there is no such folder.
fn files_under(dir: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(held) = std::fs::read_dir(&folder) else {
            continue;
        };
        for file in held {
            let path = file?.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.insert(path.clone(), std::fs::read(path)?);
            }
        }
    }
    Ok(files)
}

/// **A trial writes nothing**: not in the user's folders, not among the saves, not beside the
/// game, be a save refused or not.
#[test]
fn a_trial_writes_nothing_anywhere() -> Result<()> {
    let scratch = Scratch::new("old saves été")?;
    let root = &scratch.0;
    write_a_level_and_its_save(root)?;
    let save = std::fs::read(root.join("saves").join("slot.ksave"))?;
    std::fs::write(
        root.join("saves").join("torn.ksave"),
        &save[..save.len() / 2],
    )?;
    let player = stage(root)?;
    let [saves, dist, home] = ["saves", "dist", "home"].map(|name| root.join(name));
    std::fs::create_dir_all(&home)?;
    let before = (files_under(&saves)?, files_under(&dist)?);

    for (name, is_refused) in [("slot.ksave", false), ("torn.ksave", true)] {
        let tried = answer(root, &player, &saves.join(name))?;

        assert_eq!(tried.refused.is_some(), is_refused, "{tried:?}");
    }

    assert_eq!(files_under(&home)?.keys().collect::<Vec<_>>(), [""; 0]);
    assert!((files_under(&saves)?, files_under(&dist)?) == before);
    Ok(())
}
