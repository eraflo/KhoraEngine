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

//! What a sheet was written over, told from what it is laid over today: a body saved asleep may
//! have nothing under it since.
//!
//! See the book: concepts/physics.md, "What a game save keeps of a body".

use khora_core::asset::AssetUUID;
use khora_core::scene::SceneFile;

use super::SaveRecord;
use crate::ecs::SerializableBodyMotion;
use crate::scene::declared_cells::AsTheyAre;
use crate::scene::record::{from_record, to_record, Digest};
use crate::scene::stamp::with_nested;
use crate::scene::{CompactEncoding, SceneEncoding, SceneRecord, StampSource};

/// The registered name of the component that says whether a body is at rest.
const BODY_MOTION: &str = "BodyMotion";

/// A level as its file holds it: what tells it from another, and the stamps it links to.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::scene) struct Ground {
    file: blake3::Hash,
    stamps: Vec<AssetUUID>,
}

impl Ground {
    /// Returns the ground of the level `file` holds, `record` being what it reads as.
    pub(in crate::scene) fn of(file: &SceneFile, record: &SceneRecord) -> Self {
        Self {
            file: blake3::hash(&file.payload),
            stamps: record.imprints.iter().map(|one| one.stamp).collect(),
        }
    }
}

/// Returns a digest of what `save` lies over: `level`, and every stamp one of the two links to,
/// nested ones too, as `stamps` has them.
///
/// `save` is as its file has it. A stamp that cannot be read is one the game goes without.
pub(in crate::scene) fn digest_under(
    save: &SaveRecord,
    level: Option<&Ground>,
    stamps: &dyn StampSource,
) -> Digest {
    let nothing = blake3::Hash::from([0; blake3::OUT_LEN]);
    let mut hasher = blake3::Hasher::new();
    hasher.update(level.map_or(nothing, |level| level.file).as_bytes());
    let linked = level.into_iter().flat_map(|level| &level.stamps).copied();
    let linked = linked.chain(save.imprints.iter().map(|one| one.stamp));
    for (id, stamp) in with_nested(linked, stamps) {
        // By its digest: whatever its length, no stamp passes for the start of the next.
        let stamp = stamp.and_then(|stamp| CompactEncoding.encode(&stamp).ok());
        let stamp = stamp.map_or(nothing, |stamp| blake3::hash(&stamp));
        hasher.update(id.as_bytes()).update(stamp.as_bytes());
    }
    let mut digest = [0; 16];
    digest.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
    Digest(digest)
}

/// Has every body of `record` awake, where it was and as fast.
pub(in crate::scene) fn wake_bodies(record: &mut SceneRecord) {
    for page in &mut record.pages {
        let at = page.components.iter().position(|name| name == BODY_MOTION);
        let motions = at.and_then(|at| page.columns.get_mut(at));
        for value in motions.into_iter().flatten() {
            // One that cannot be read is refused where it loads.
            let motion = from_record::<SerializableBodyMotion>(value, &mut AsTheyAre);
            let Some(mut motion) = motion.ok().filter(|motion| motion.asleep) else {
                continue;
            };
            motion.asleep = false;
            if let Ok(awake) = to_record(&motion, &mut AsTheyAre) {
                *value = awake.into();
            }
        }
    }
}
