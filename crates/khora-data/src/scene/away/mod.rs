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

//! What left the level it came from, kept as that level had it: what an author changed of it
//! since is told by it.
//!
//! See the book: concepts/saves.md, "What left its level".

mod catching_up;
mod levels_today;
mod rejoined;

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;

use super::zone::{kept, ZoneLevel};
use super::{
    collapse, expand, read_into, read_scene_file, write_scene_file, CompactEncoding, SaveError,
    SceneRecord, StampSource,
};
use crate::ecs::World;

pub(super) use catching_up::{Place, PlaceRead};
pub(super) use levels_today::{LevelRead, LevelsToday};

/// Entities away from where their level brought them, as that level had them.
#[derive(Debug, Clone, PartialEq)]
pub struct Away {
    /// The zone their level was opened as; `None` for the level of the game itself.
    pub home: Option<ZoneId>,
    /// Their level.
    pub level: AssetUUID,
    /// Who they are.
    pub ids: BTreeSet<PersistentId>,
    /// What their level held of them, and of what hung from them: a scene, its imprints links.
    pub(in crate::scene) record: SceneFile,
}

impl Away {
    /// Returns those `ids` names of `level`, the one known as `id`, as it has them.
    ///
    /// `None` when it has none of them. What hangs from them is noted down to one `is_noted`
    /// refuses. Its imprints were expanded from `stamps`.
    ///
    /// # Errors
    ///
    /// They cannot be written.
    pub(super) fn of(
        level: &ZoneLevel,
        id: AssetUUID,
        ids: impl IntoIterator<Item = PersistentId>,
        is_noted: impl Fn(PersistentId) -> bool,
        stamps: &dyn StampSource,
    ) -> Result<Option<Arc<Self>>, SaveError> {
        let ids: BTreeSet<_> = ids.into_iter().filter(|id| level.holds(*id)).collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let record = collapse(&level.beneath(&ids, is_noted), stamps)?;
        let record = write_scene_file(&record, &CompactEncoding);
        Ok(Some(Arc::new(Self {
            home: level.zone(),
            level: id,
            ids,
            record: record.map_err(|error| SaveError::Encoding(error.0))?,
        })))
    }

    /// Returns those of `away` still away once `zone` of `world` is left: one that came back
    /// to it is of its level again.
    pub fn but_home(away: &[Arc<Self>], world: &World, zone: ZoneId) -> Vec<Arc<Self>> {
        let still = away.iter().filter_map(|away| {
            away.retaining(|id| away.home != Some(zone) || !is_in(world, zone, id))
        });
        still.collect()
    }

    /// Returns those of `away` that came back to `zone` of `world`, where they are from.
    pub fn back_home(away: &[Arc<Self>], world: &World, zone: ZoneId) -> Vec<Arc<Self>> {
        let own = away.iter().filter(|away| away.home == Some(zone));
        own.filter_map(|away| away.retaining(|id| is_in(world, zone, id)))
            .collect()
    }

    /// Returns what their level held, read as `levels` are today, its imprints expanded.
    ///
    /// # Errors
    ///
    /// It cannot be read, or a stamp cannot.
    pub(super) fn read(&self, levels: &LevelsToday<'_>) -> Result<SceneRecord, String> {
        let record = read_scene_file(&self.record).map_err(|error| error.to_string())?;
        let (record, _) = read_into(levels.catalog, record);
        expand(&record, levels.stamps).map_err(|failure| failure.message)
    }

    /// Returns these, the parts of their imprints that are `whole` apart from the others.
    ///
    /// One a sheet draws whole, not as a part of its imprint, has the values its stamp gave it
    /// then, `stamps`; an imprint has those of the stamp of the day it is read.
    ///
    /// # Errors
    ///
    /// They cannot be written.
    pub(super) fn loosened(
        self: &Arc<Self>,
        whole: &HashSet<PersistentId>,
        stamps: &dyn StampSource,
    ) -> Result<Vec<Arc<Self>>, SaveError> {
        let as_is = || Ok(vec![Arc::clone(self)]);
        // One that cannot be read, or whose stamp cannot, is told where it is caught up.
        let Ok(record) = read_scene_file(&self.record) else {
            return as_is();
        };
        if record.imprints.is_empty() {
            return as_is();
        }
        let Ok(expanded) = expand(&record, stamps) else {
            return as_is();
        };
        let roots = record.imprints.iter().map(|imprint| imprint.root);
        let mut plain: HashSet<PersistentId> = record.entities.iter().copied().collect();
        roots.for_each(|root| {
            plain.remove(&root);
        });
        let is_loose = |id: PersistentId| whole.contains(&id) && !plain.contains(&id);
        let Some(loose) = self.retaining(is_loose) else {
            return as_is();
        };
        let record = kept(&expanded, |id| loose.ids.contains(&id));
        let record = write_scene_file(&record, &CompactEncoding);
        let loose = Arc::new(Self {
            record: record.map_err(|error| SaveError::Encoding(error.0))?,
            ..Self::clone(&loose)
        });
        let rest = self.retaining(|id| !is_loose(id));
        Ok(rest.into_iter().chain([loose]).collect())
    }

    /// Returns these but those `is_kept` refuses; `None` when no one is left.
    pub(super) fn retaining(
        self: &Arc<Self>,
        is_kept: impl Fn(PersistentId) -> bool,
    ) -> Option<Arc<Self>> {
        if self.ids.iter().all(|id| is_kept(*id)) {
            return (!self.ids.is_empty()).then(|| Arc::clone(self));
        }
        let ids = self.ids.iter().copied().filter(|id| is_kept(*id));
        let ids: BTreeSet<_> = ids.collect();
        (!ids.is_empty()).then(|| {
            Arc::new(Self {
                ids,
                ..Self::clone(self)
            })
        })
    }
}

/// Returns whether `id` is alive in `zone` of `world`.
fn is_in(world: &World, zone: ZoneId, id: PersistentId) -> bool {
    let entity = world.entity_with_id(id);
    entity.and_then(|entity| world.zone_of(entity)) == Some(zone)
}

/// Adds to `kept` those of `gone` it does not know: what is kept was taken first.
pub(super) fn take_in(kept: &mut Vec<Arc<Away>>, gone: &Arc<Away>) {
    let is_new = |id| !kept.iter().any(|away| away.ids.contains(&id));
    let new = gone.retaining(is_new);
    kept.extend(new);
}

/// Has `kept` hold those of `newer` as it says, whatever it said of them.
pub(super) fn renew(kept: &mut Vec<Arc<Away>>, newer: &Arc<Away>) {
    let former = std::mem::take(kept).into_iter();
    kept.extend(former.filter_map(|away| away.retaining(|id| !newer.ids.contains(&id))));
    kept.push(Arc::clone(newer));
}
