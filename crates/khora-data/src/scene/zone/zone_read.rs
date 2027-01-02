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

//! A zone or a game read whole, its entities asleep known, to be prepared.

use khora_core::ecs::{PersistentId, ReservationHold};

use crate::ecs::{EntityDirectory, Sleepers};
use crate::scene::apply::prepare_given;
use crate::scene::component_registration::Kept;
use crate::scene::load::elsewhere::{Elsewhere, SheetNames};
use crate::scene::load::ties::Ties;
use crate::scene::session_only_read::SessionOnlyRead;
use crate::scene::{LoadCatalog, LoadFailure, Prepared, SceneRecord};

/// What a zone opens from, once its sheet is laid over its level; or a game, all its parts.
pub(in crate::scene) struct ZoneRead {
    pub(in crate::scene) record: SceneRecord,
    pub(in crate::scene) kept: Kept,
    /// Its entities asleep.
    pub(in crate::scene) sleepers: Option<Sleepers>,
    /// Those of them, and of its level, that wait for one gone elsewhere.
    pub(in crate::scene) waiting: Vec<PersistentId>,
    /// Whom its sheet names by a name of their own.
    pub(in crate::scene) names: SheetNames,
}

impl ZoneRead {
    /// Prepares its load against `catalog`, its ids held by `hold`.
    ///
    /// Those of its sleepers it brings land under the ids they sleep under, and its values name the entities of
    /// `directory`.
    ///
    /// # Errors
    ///
    /// As [`prepare_zone_with`](super::prepare_zone_with).
    pub(in crate::scene) fn prepare(
        self,
        catalog: &LoadCatalog,
        hold: ReservationHold,
        directory: &EntityDirectory,
    ) -> Result<Prepared, LoadFailure> {
        let (sleepers, names) = (self.sleepers.as_ref(), self.names);
        let waiting = self.waiting.iter().map(|id| {
            let asleep = directory.entity(*id);
            (asleep.unwrap_or_else(|| hold.reserve()), *id)
        });
        let waiting: Vec<_> = waiting.collect();
        let elsewhere = Elsewhere::of(directory, sleepers, names).with_waiting(&waiting);
        let ties = Ties {
            given: elsewhere.asleep(&self.record.entities).collect(),
            elsewhere: Some(&elsewhere),
        };
        let refused = SessionOnlyRead::Refused;
        let mut prepared = prepare_given(catalog, hold, &self.record, self.kept, ties, refused)?;
        prepared.bound.named = elsewhere.into_named();
        prepared.bound.waiting = waiting;
        prepared.bound.woken = std::mem::take(&mut prepared.given);
        prepared.wakes = sleepers.map(|sleepers| sleepers.number);
        Ok(prepared)
    }
}
