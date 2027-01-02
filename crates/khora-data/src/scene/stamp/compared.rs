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

//! The stamps a collapse compares imprints with, each laid and read once.

use std::collections::hash_map::Entry;
use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::super::apply::LoadFailure;
use super::super::capture::SaveError;
use super::super::save::read_to_compare;
use super::super::scene_record::SceneRecord;
use super::super::DeclaredRecord;
use super::rekey::{moved, remap_record};
use super::{stamp_under, untied, Stack, StampSource};

/// The stamps met so far, laid under their own roots.
#[derive(Default)]
pub(super) struct Compared(HashMap<AssetUUID, Laid>);

impl Compared {
    /// Returns `stamp` as its unchanged imprint at `root` is, to compare the real one with.
    ///
    /// # Errors
    /// The stamp, or one it holds, is missing, contains itself or cannot be read.
    pub(super) fn laid(
        &mut self,
        stamp: AssetUUID,
        root: PersistentId,
        stamps: &dyn StampSource,
    ) -> Result<LaidAt<'_>, LoadFailure> {
        let laid = match self.0.entry(stamp) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(place) => {
                // Nothing is loaded from it: what laying it adapted is not reported.
                let (base, _) = stamp_under(stamp, root, stamps, &mut Stack::new())?;
                let base = untied(&base);
                place.insert(Laid {
                    root,
                    base,
                    read: None,
                })
            }
        };
        let mut map = HashMap::with_capacity(laid.base.entities.len());
        let place = (laid.root, root);
        moved(stamp, place, &|_| None, stamps, &mut Stack::new(), &mut map)?;
        Ok(LaidAt { laid, map })
    }
}

/// A stamp laid at the root of the first of its imprints met.
struct Laid {
    root: PersistentId,
    base: SceneRecord,
    /// As this build reads it, and the declarations it was read under.
    read: Option<(Vec<DeclaredRecord>, SceneRecord)>,
}

/// A stamp as one of its imprints lays it.
pub(super) struct LaidAt<'l> {
    laid: &'l mut Laid,
    /// What each of its entities is in that imprint.
    map: HashMap<PersistentId, PersistentId>,
}

impl LaidAt<'_> {
    /// Returns how the stamp declares its components.
    pub(super) fn declared(&self) -> &[DeclaredRecord] {
        &self.laid.base.declared
    }

    /// Returns the imprint as this build reads it under `declared`.
    ///
    /// # Errors
    /// It cannot be read.
    pub(super) fn read_under(
        &mut self,
        declared: &[DeclaredRecord],
    ) -> Result<SceneRecord, SaveError> {
        let Laid { base, read, .. } = &mut *self.laid;
        let read = match read.take() {
            Some(known) if known.0 == declared => read.insert(known),
            _ => {
                // Refused, it is read again as it is here, for the failure to name who is there.
                let held = read_to_compare(base, declared)
                    .or_else(|_| read_to_compare(&remap_record(base, &self.map), declared))?;
                read.insert((declared.to_vec(), held))
            }
        };
        Ok(remap_record(&read.1, &self.map))
    }
}
