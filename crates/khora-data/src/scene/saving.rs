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

//! Game saves written off the frame, from a photo of the world.
//!
//! See the book: concepts/saves.md, "Saving while the game runs".

use std::path::PathBuf;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::event::Supersedes;
use khora_core::scene::{SceneFile, SerializationGoal};

use super::save::GameZones;
use super::stamp::StampSource;
use super::zone::LevelSource;
use crate::ecs::WorldPhoto;

/// What a game save filed off the frame is known by, until its outcome is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SaveTicket(pub u64);

/// A game save a host asks for.
#[derive(Debug, Clone)]
pub struct GameSave {
    /// The file it is written to.
    pub path: PathBuf,
    /// The level of the game itself; `None` when all of it is in zones.
    pub level: Option<GameLevel>,
    /// What the file is for, which picks its encoding.
    pub goal: SerializationGoal,
}

/// The level of a game itself, what is of no zone lies over it.
#[derive(Debug, Clone)]
pub struct GameLevel {
    /// The level.
    pub id: AssetUUID,
    /// Its scene file.
    pub file: Arc<SceneFile>,
}

/// A game save filed to be written off the frame.
#[derive(Clone)]
pub struct GameSaveRequest {
    /// What its outcome is filed under.
    pub ticket: SaveTicket,
    /// What the host asked for.
    pub save: GameSave,
    /// The world as it was when the save was filed.
    pub photo: Arc<WorldPhoto>,
    /// The zones of the game, as they were then.
    pub zones: GameZones,
    /// Where the stamps its imprints link to are read from, as they were then.
    pub stamps: Arc<dyn StampSource + Send + Sync>,
    /// Where the studio's directives are read from.
    pub levels: Arc<dyn LevelSource>,
}

impl std::fmt::Debug for GameSaveRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GameSaveRequest")
            .field("ticket", &self.ticket)
            .field("save", &self.save)
            .finish_non_exhaustive()
    }
}

impl Supersedes for GameSaveRequest {
    const COALESCES: bool = true;

    fn supersedes(&self, earlier: &Self) -> bool {
        self.save.path == earlier.save.path
    }
}

/// What writes a game save off the frame: the runtime's, read by the `loading` family's lanes.
pub trait GameSaving: Send + Sync {
    /// Writes `request`'s file and files its outcome under its ticket.
    fn save(&self, request: GameSaveRequest);
}

#[cfg(test)]
mod tests {
    //! Which of two saves filed makes the other pointless.

    use super::*;
    use crate::ecs::World;
    use crate::scene::{write_scene_file, CompactEncoding, NoLevels, NoStamps, SceneRecord};

    /// The request `n`, of a save of the level `level` to `path` for `goal`.
    fn request(n: u64, path: &str, level: &str, goal: SerializationGoal) -> GameSaveRequest {
        let base = write_scene_file(&SceneRecord::default(), &CompactEncoding);
        GameSaveRequest {
            ticket: SaveTicket(n),
            save: GameSave {
                path: PathBuf::from(path),
                level: Some(GameLevel {
                    id: AssetUUID::new_v5(level),
                    file: Arc::new(base.expect("an empty level is written")),
                }),
                goal,
            },
            photo: Arc::new(World::new().photo()),
            zones: GameZones::default(),
            stamps: Arc::new(NoStamps),
            levels: Arc::new(NoLevels),
        }
    }

    /// Whatever else the two differ by: one file holds one save.
    #[test]
    fn a_save_supersedes_one_filed_earlier_to_the_same_file() {
        let first = request(
            1,
            "slots/a.save",
            "one",
            SerializationGoal::SmallestFileSize,
        );
        for (level, goal) in [
            ("one", SerializationGoal::SmallestFileSize),
            ("two", SerializationGoal::HumanReadableDebug),
        ] {
            let newer = request(2, "slots/a.save", level, goal);
            assert!(newer.supersedes(&first), "of {level}, for {goal:?}");
        }
        const { assert!(GameSaveRequest::COALESCES, "a channel looks for it") };
    }

    #[test]
    fn a_save_never_supersedes_one_to_another_file() {
        let goal = SerializationGoal::SmallestFileSize;
        let first = request(1, "slots/a.save", "one", goal);
        for path in ["slots/b.save", "a.save", "slots/a.save.old", "other/a.save"] {
            let newer = request(2, path, "one", goal);
            assert!(!newer.supersedes(&first), "to {path}");
        }
    }
}
