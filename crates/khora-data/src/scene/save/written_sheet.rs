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

//! One sheet of a game as it is written: its file, what it leaves out, whom it names.

use khora_core::asset::AssetUUID;
use khora_core::scene::SceneFile;

use super::{capture_save_among, write_save_file};
use crate::ecs::{EntityDirectory, World};
use crate::scene::elsewhere::{Elsewhere, SheetNames};
use crate::scene::record::ReportEntry;
use crate::scene::{SaveError, SceneEncoding, SceneRecord, StampSource};

/// A sheet written: a zone's, or the game's own.
pub(in crate::scene) struct WrittenSheet {
    pub(in crate::scene) file: SceneFile,
    /// What it could not write as it is.
    pub(in crate::scene) left_out: Vec<ReportEntry>,
    /// Whom its values name outside it.
    pub(in crate::scene) names: SheetNames,
}

impl WrittenSheet {
    /// Writes how `world` differs from `below`, of the level `level`, with `encoding`.
    ///
    /// The entities outside `world` are who `directory` says.
    ///
    /// # Errors
    ///
    /// As [`capture_save`](super::capture_save), or the encoding cannot write it.
    pub(in crate::scene) fn of(
        world: &World,
        (level, below): (Option<AssetUUID>, &SceneRecord),
        directory: &EntityDirectory,
        stamps: &dyn StampSource,
        encoding: &dyn SceneEncoding,
    ) -> Result<Self, SaveError> {
        let elsewhere = Elsewhere::of(directory, None, SheetNames::default());
        let captured = capture_save_among(world, level, below, stamps, Some(&elsewhere));
        let (save, left_out) = captured?;
        let file = write_save_file(&save, encoding);
        Ok(Self {
            file: file.map_err(|error| SaveError::Encoding(error.0))?,
            left_out,
            names: elsewhere.into_names(),
        })
    }
}
