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

//! A level without its imprints whose stamp the game goes without.

use std::borrow::Cow;

use khora_core::asset::AssetUUID;

use super::hierarchy::Hierarchy;
use crate::scene::zone::kept;
use crate::scene::{LoadFailure, SceneRecord, StampSource};

/// Returns `level` without its imprints that lack a stamp and all that hangs from them, and the
/// stamps they lack.
///
/// # Errors
///
/// A stamp the game does not go without cannot be read.
pub(in crate::scene) fn without_gaps<'l>(
    level: &'l SceneRecord,
    stamps: &dyn StampSource,
) -> Result<(Cow<'l, SceneRecord>, Vec<AssetUUID>), LoadFailure> {
    let mut imprints = level.imprints.iter();
    if !imprints.any(|imprint| stamps.is_left_out(imprint.stamp)) {
        return Ok((Cow::Borrowed(level), Vec::new()));
    }
    let mut hierarchy = Hierarchy::default();
    hierarchy.note_parents(level);
    hierarchy.note_imprints(&level.imprints, stamps)?;
    let mut entities = level.entities.clone();
    entities.extend(level.imprints.iter().map(|imprint| imprint.root));
    let there = entities.iter().copied().collect();
    let gaps = hierarchy.needs();
    let gone = hierarchy.beneath(&entities, &there, hierarchy.lacking(), &gaps);
    let imprints = level.imprints.iter();
    let imprints = imprints.filter(|imprint| !gone.contains_key(&imprint.root));
    let level = SceneRecord {
        imprints: imprints.cloned().collect(),
        ..kept(level, |id| !gone.contains_key(&id))
    };
    Ok((Cow::Owned(level), gaps.into_iter().collect()))
}
