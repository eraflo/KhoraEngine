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

//! [`Links`]: the copies a copy is made on, as a run finds them.

use std::collections::{HashSet, VecDeque};

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::residency::{Form, Needed, Residency};
use khora_core::sync::{LockExt, RwLockExt};

use super::{MadeWith, ResidencyRegistration, Runner, Ticket};

/// The copies one copy is made on.
pub(super) struct Links<R: Residency> {
    /// Every copy it is made on, held or not.
    pub(super) linked: Vec<AssetUUID>,
    /// Those held, each with its generation.
    pub(super) with: MadeWith,
    /// Whether one of them is not held; it has been asked for.
    pub(super) missing: bool,
    /// Whether one of them is being made again.
    pub(super) stale: bool,
    /// For a derived form, its base form's copy.
    pub(super) base: Option<AssetUUID>,
    /// That base copy, when it is held.
    pub(super) base_held: Option<AssetHandle<R::Resident>>,
}

impl<R: Residency> Default for Links<R> {
    fn default() -> Self {
        Self {
            linked: Vec::new(),
            with: MadeWith::new(),
            missing: false,
            stale: false,
            base: None,
            base_held: None,
        }
    }
}

impl<R: Residency> Runner<'_, R> {
    /// Returns what the copy `uuid`, the `form` of `source`, is made on; asks for what is missing.
    ///
    /// A derived form is made on its base form's copy, put ahead of it in `queue` once a run when
    /// it is missing (`behind_base`); a base form on the copies of what its source needs, in the
    /// forms it names.
    pub(super) fn links_of(
        &self,
        uuid: AssetUUID,
        source_uuid: AssetUUID,
        form: R::Form,
        source: &R::Source,
        behind_base: &mut HashSet<AssetUUID>,
        queue: &mut VecDeque<AssetUUID>,
    ) -> Links<R> {
        let mut links = Links::default();
        if let Some(base) = R::derives(form, self.runtime) {
            let base_copy = AssetUUID::form_of(source_uuid, base.label());
            links.base = Some(base_copy);
            self.ledger
                .lineage
                .bases
                .lock_recovered()
                .insert(uuid, base_copy);
            links.linked.push(base_copy);
            let held = {
                let copies = self.copies.read_recovered();
                copies
                    .generation(&base_copy)
                    .zip(copies.get(&base_copy).cloned())
            };
            match held {
                Some((copy, handle)) => {
                    links.with.push((base_copy, copy));
                    links.base_held = Some(handle);
                    links.stale |= self.ledger.remaking(&base_copy);
                }
                None => {
                    self.registration.copies.ask(
                        self.runtime,
                        self.store,
                        source_uuid,
                        base.label(),
                    );
                    links.missing = true;
                    if behind_base.insert(uuid) {
                        queue.push_front(uuid);
                        queue.push_front(base_copy);
                    }
                }
            }
            return links;
        }
        self.ledger.lineage.bases.lock_recovered().remove(&uuid);
        let mut needed = Vec::new();
        R::needs(source, &mut needed);
        for Needed {
            kind,
            uuid: dependency,
            form: label,
        } in needed
        {
            let Some(maker) = ResidencyRegistration::dependency_of_kind(kind) else {
                continue;
            };
            let copy_uuid = AssetUUID::form_of(dependency, label);
            if links.linked.contains(&copy_uuid) {
                continue;
            }
            links.linked.push(copy_uuid);
            match maker.copies.copy_generation(self.store, copy_uuid) {
                Some(copy) => {
                    links.with.push((copy_uuid, copy));
                    links.stale |= maker.copies.remaking(self.store, copy_uuid);
                }
                None => {
                    maker
                        .copies
                        .ask(self.runtime, self.store, dependency, label);
                    links.missing = true;
                }
            }
        }
        links
    }

    /// Leaves `uuid` without a copy until those of `linked` it lacks are there.
    pub(super) fn wait_on_missing(&self, uuid: AssetUUID, linked: Vec<AssetUUID>) {
        self.retire(&uuid);
        self.ledger.record_waiting(uuid, linked);
        // A copy chained on a dependency not landed yet stays in flight:
        // it lands with that dependency.
        let chained = self
            .ledger
            .off_frame
            .in_flight
            .lock_recovered()
            .get(&uuid)
            .is_some_and(|(_, with)| {
                with.iter()
                    .any(|(_, generation)| Ticket::in_place_of(*generation).is_some())
            });
        if !chained {
            self.ledger.take_in_flight(&uuid);
        }
    }
}
