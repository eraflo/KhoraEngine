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

//! A stamp source that reads another's as the world's imprints were laid from them, its files left alone.

use khora_core::asset::AssetUUID;

use super::super::super::scene_record::SceneRecord;
use super::super::StampSource;

/// The stamps of `0` as they were laid, even one whose file does not read.
pub(in crate::scene::stamp) struct AsLaid<'a>(pub(in crate::scene::stamp) &'a dyn StampSource);

impl StampSource for AsLaid<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.0.stamp(id)
    }
}
