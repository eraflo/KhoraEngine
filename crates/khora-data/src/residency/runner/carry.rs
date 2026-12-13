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

//! Carrying a residency's copies onto the room a reclaim gave back.

use std::collections::VecDeque;

use khora_core::asset::{Asset, AssetHandle, AssetUUID};
use khora_core::residency::{Form, Residency, ResidencyError};
use khora_core::sync::{LockExt, RwLockExt};

use super::{registration, Runner, Wanted};
use crate::assets::NamedSet;

impl<R: Residency> Runner<'_, R> {
    /// Carries every copy held onto the room a reclaim gave back, in the order they were made.
    ///
    /// A copy nothing wants any more is taken off. One the residency cannot
    /// carry is taken out and made again from its source, after the run's
    /// other copies; one the target has no room for stays where it stands,
    /// carried on a later run. A copy whose source changed since it was made
    /// (`remaking`, whose new make asked for the room, among them) is not
    /// carried first: it stays where it stands and its new make goes to the
    /// front of the queue, ahead of the copies not made yet. Its old copy is
    /// carried only if that make is refused ([`carry_left`](Self::carry_left)).
    pub(super) fn carry_held(
        &self,
        target: &mut R::Target<'_>,
        remaking: Option<AssetUUID>,
        queue: &mut VecDeque<AssetUUID>,
    ) {
        let held: Vec<(AssetUUID, u64, AssetHandle<R::Resident>)> = {
            let copies = self.copies.read_recovered();
            let mut held: Vec<_> = copies
                .keys()
                .filter_map(|uuid| {
                    let generation = copies.generation(&uuid)?;
                    Some((uuid, generation, copies.get(&uuid)?.clone()))
                })
                .collect();
            held.sort_by_key(|(_, generation, _)| *generation);
            held
        };
        self.ledger.next_run.stranded.lock_recovered().clear();
        let named = self.named_set();
        let mut remade = Vec::new();
        for (uuid, copy_generation, copy) in held {
            if !self.still_wanted(uuid, &named) {
                self.take_off(uuid);
                continue;
            }
            if Some(uuid) == remaking || self.is_stale(uuid) {
                self.ledger
                    .next_run
                    .stranded
                    .lock_recovered()
                    .insert(uuid, copy_generation);
                if Some(uuid) != remaking {
                    remade.push(uuid);
                }
                continue;
            }
            self.carry(target, uuid, copy_generation, &copy, queue);
        }
        for uuid in remade.into_iter().rev().chain(remaking) {
            queue.push_front(uuid);
        }
    }

    /// Carries the copies a reclaim found no room for, now that one may have
    /// some, in the order they were made.
    ///
    /// A copy whose source changed since is left to its new make, which
    /// carries it if refused. A copy without room asks for a reclaim, once a
    /// run; one made again since it was left, or gone, is dropped from the ones
    /// to carry.
    pub(super) fn carry_stranded(
        &self,
        target: &mut R::Target<'_>,
        reclaimed: &mut bool,
        queue: &mut VecDeque<AssetUUID>,
    ) {
        let mut stranded: Vec<(AssetUUID, u64)> = self
            .ledger
            .next_run
            .stranded
            .lock_recovered()
            .iter()
            .map(|(uuid, generation)| (*uuid, *generation))
            .collect();
        stranded.sort_by_key(|(_, generation)| *generation);
        for (uuid, _) in stranded {
            if self.is_stale(uuid) {
                continue;
            }
            if !self.carry_left(target, uuid, reclaimed, queue) {
                return;
            }
        }
    }

    /// Carries the copy of `uuid` a reclaim left where it stood, if any.
    ///
    /// Without room, it asks for a reclaim once a run, which carries every
    /// copy held: then returns `false`. A copy gone, made again since, or that
    /// nothing wants any more is dropped from the ones to carry.
    pub(super) fn carry_left(
        &self,
        target: &mut R::Target<'_>,
        uuid: AssetUUID,
        reclaimed: &mut bool,
        queue: &mut VecDeque<AssetUUID>,
    ) -> bool {
        let Some(left) = self
            .ledger
            .next_run
            .stranded
            .lock_recovered()
            .get(&uuid)
            .copied()
        else {
            return true;
        };
        let copy = {
            let copies = self.copies.read_recovered();
            copies
                .get(&uuid)
                .cloned()
                .filter(|_| copies.generation(&uuid) == Some(left))
        };
        let Some(copy) = copy else {
            self.ledger.next_run.stranded.lock_recovered().remove(&uuid);
            return true;
        };
        if !self.still_wanted(uuid, &self.named_set()) {
            self.take_off(uuid);
            return true;
        }
        match R::carry(&copy, target) {
            Some(Err(refusal)) if refusal.no_room => {
                if !*reclaimed {
                    *reclaimed = true;
                    if R::reclaim(target) {
                        self.carry_held(target, None, queue);
                        return false;
                    }
                }
            }
            carried => {
                self.ledger.next_run.stranded.lock_recovered().remove(&uuid);
                self.carried(uuid, carried, queue);
            }
        }
        true
    }

    /// Returns whether the source of the copy of `uuid` changed since the copy was made.
    fn is_stale(&self, uuid: AssetUUID) -> bool {
        let (source, _) = self.ledger.lineage.forms.lock_recovered().resolve(uuid);
        let current = self.sources.read_recovered().generation(&source);
        self.ledger.lineage.made.lock_recovered().source_of(&uuid) != current
    }

    /// Carries the copy of `uuid` onto the room a reclaim gave back.
    fn carry(
        &self,
        target: &mut R::Target<'_>,
        uuid: AssetUUID,
        copy_generation: u64,
        copy: &R::Resident,
        queue: &mut VecDeque<AssetUUID>,
    ) {
        match R::carry(copy, target) {
            Some(Err(refusal)) if refusal.no_room => {
                self.ledger
                    .next_run
                    .stranded
                    .lock_recovered()
                    .insert(uuid, copy_generation);
            }
            carried => self.carried(uuid, carried, queue),
        }
    }

    /// Stores the copy of `uuid` carried, keeping what it was made from; with
    /// none, takes the copy out and queues it to be made again from its source.
    fn carried(
        &self,
        uuid: AssetUUID,
        carried: Option<Result<R::Resident, ResidencyError>>,
        queue: &mut VecDeque<AssetUUID>,
    ) {
        let made = {
            let made = self.ledger.lineage.made.lock_recovered();
            made.source_of(&uuid).zip(made.with_of(&uuid))
        };
        match (carried, made) {
            (Some(Ok(copy)), Some((generation, with))) => {
                registration::replace_copy::<R>(
                    self.store,
                    uuid,
                    AssetHandle::new(copy),
                    generation,
                    with,
                );
            }
            (carried, _) => {
                if let Some(Err(refusal)) = carried {
                    log::error!("{refusal}");
                }
                self.retire(&uuid);
                self.ledger.lineage.made.lock_recovered().forget_copy(&uuid);
                queue.push_back(uuid);
            }
        }
    }

    /// Returns what the references of the world and the runtime name, as the residency reads it.
    fn named_set(&self) -> NamedSet {
        match self.registration.wanted {
            Wanted::NamedBy(holders) => NamedSet::scan_holders(self.world, self.runtime, holders),
            Wanted::Named => NamedSet::scan(self.world, self.runtime, self.store),
            Wanted::Dependency => NamedSet::default(),
        }
    }

    /// Returns whether the copy of `uuid` is still wanted: its source named
    /// as the residency reads it, or the copy depended on.
    fn still_wanted(&self, uuid: AssetUUID, named: &NamedSet) -> bool {
        let (source, form) = self.ledger.lineage.forms.lock_recovered().resolve(uuid);
        let kind = <R::Source as Asset>::KIND;
        let by_name = form == <R::Form as Form>::BASE
            && match self.registration.wanted {
                Wanted::Named => named.names(source, kind),
                Wanted::NamedBy(holders) => named.named_by(holders, source, kind),
                Wanted::Dependency => false,
            };
        by_name || self.registration.wanted_as_dependency(self.store, uuid)
    }
}
