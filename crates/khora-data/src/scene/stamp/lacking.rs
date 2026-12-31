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

//! The stamps that cannot be had, and those that hold one.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::rekey::members;
use super::sources::ReadOnce;
use super::{Stack, StampSource};
use crate::scene::{LoadFailure, SceneRecord};

/// Returns whether `stamps` has the stamp `id`: one that reads, holds something, and not itself.
pub(in crate::scene) fn is_there(id: AssetUUID, stamps: &dyn StampSource) -> bool {
    let is_read = stamps.stamp(id).is_ok_and(|one| !one.entities.is_empty());
    is_read && !held_by(nested(id, stamps), stamps).contains(&id)
}

/// Returns those of `linked`, and of the stamps they hold, that `stamps` does not have.
pub(in crate::scene) fn missing_among(
    linked: impl IntoIterator<Item = AssetUUID>,
    stamps: &dyn StampSource,
) -> BTreeSet<AssetUUID> {
    let stamps = ReadOnce::new(stamps);
    let all = held_by(linked, &stamps).into_iter();
    all.filter(|id| !is_there(*id, &stamps)).collect()
}

/// Returns `linked` and every stamp they hold, at any depth, each with its record.
///
/// `None` for one that cannot be read, or that the game goes without: what it holds is not listed for it.
pub(in crate::scene) fn with_nested(
    linked: impl IntoIterator<Item = AssetUUID>,
    stamps: &dyn StampSource,
) -> BTreeMap<AssetUUID, Option<SceneRecord>> {
    let mut next: Vec<AssetUUID> = linked.into_iter().collect();
    let mut read = BTreeMap::new();
    while let Some(id) = next.pop() {
        if read.contains_key(&id) {
            continue;
        }
        let is_read = !stamps.is_left_out(id);
        let stamp = is_read.then(|| stamps.stamp(id).ok()).flatten();
        let nested = stamp.iter().flat_map(|stamp| &stamp.imprints);
        next.extend(nested.map(|imprint| imprint.stamp));
        read.insert(id, stamp);
    }
    read
}

/// Returns the stamps the game goes without for lack of which `stamp`, left out, is.
pub(in crate::scene) fn lacking(stamp: AssetUUID, stamps: &dyn StampSource) -> BTreeSet<AssetUUID> {
    let mut lacking = BTreeSet::new();
    let mut met = HashSet::from([stamp]);
    let mut next = vec![stamp];
    while let Some(one) = next.pop() {
        let nested = nested(one, stamps).into_iter();
        let nested: Vec<_> = nested.filter(|id| stamps.is_left_out(*id)).collect();
        // One that holds itself is at fault, whatever else it lacks.
        if nested.is_empty() || held_by(nested.iter().copied(), stamps).contains(&one) {
            lacking.insert(one);
            continue;
        }
        next.extend(nested.into_iter().filter(|id| met.insert(*id)));
    }
    lacking
}

/// Returns every entity of an imprint of `stamp` rooted at `root`, itself among them.
///
/// # Errors
///
/// A stamp cannot be read, or contains itself.
pub(in crate::scene) fn members_of(
    stamp: AssetUUID,
    root: PersistentId,
    stamps: &dyn StampSource,
) -> Result<Vec<PersistentId>, LoadFailure> {
    let members = members(stamp, root, stamps, &mut Stack::new())?;
    Ok(members.into_iter().map(|(_, id)| id).collect())
}

/// Returns the stamps `id` links to; none when it does not read.
fn nested(id: AssetUUID, stamps: &dyn StampSource) -> Vec<AssetUUID> {
    let read = stamps.stamp(id).unwrap_or_default();
    read.imprints.iter().map(|imprint| imprint.stamp).collect()
}

/// Returns `linked` and every stamp they hold, at any depth.
fn held_by(
    linked: impl IntoIterator<Item = AssetUUID>,
    stamps: &dyn StampSource,
) -> HashSet<AssetUUID> {
    let mut next: Vec<AssetUUID> = linked.into_iter().collect();
    let mut met = HashSet::new();
    while let Some(id) = next.pop() {
        if met.insert(id) {
            next.extend(nested(id, stamps));
        }
    }
    met
}
