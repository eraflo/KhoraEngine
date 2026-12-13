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

//! Chaining a residency's copies on a copy made in a pass.

use khora_core::asset::AssetUUID;
use khora_core::residency::{Form, Needed};
use khora_core::sync::{LockExt, RwLockExt};

use crate::assets::AssetStore;
use crate::residency::runner::{
    ChainedRequests, CopyPass, CopyRequest, MadeOffFrame, MadeWith, ResidencyLedger,
    ResidencyRegistration, Wanted,
};

/// Chains, in `pass`, the copies of `R` linked to the copy of `made` the pass just made.
///
/// A copy is chained when every copy it is made on was made in the pass, or
/// is current in the store; it is then made in the pass, on what the pass
/// made, and lands at the same boundary. Any other waits for its runner.
pub(in crate::residency::runner) fn chain<R: MadeOffFrame>(
    store: &AssetStore,
    made: AssetUUID,
    pass: &mut CopyPass,
) {
    if !pass.is_on::<R::Device>() {
        return;
    }
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return;
    };
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let linked: Vec<AssetUUID> = ledger
        .lineage
        .made
        .lock_recovered()
        .dependents_of(&made)
        .collect();
    for uuid in linked {
        if !pass.take(uuid) {
            continue;
        }
        let Some(request) = chained::<R>(store, registration, &ledger, uuid, pass) else {
            // Not chained: left to its runner, as if the pass had not seen it.
            pass.forget(uuid);
            continue;
        };
        store.ledger::<ChainedRequests<R::Device>>().push(request);
    }
}

/// Returns the request of the copy of `uuid`, made in `pass`, if all it is made on is there.
fn chained<R: MadeOffFrame>(
    store: &AssetStore,
    registration: &ResidencyRegistration,
    ledger: &ResidencyLedger<R>,
    uuid: AssetUUID,
    pass: &CopyPass,
) -> Option<CopyRequest<R::Device>> {
    let (source_uuid, form) = ledger.lineage.forms.lock_recovered().resolve(uuid);
    let (source, generation) = {
        let sources = store.store::<R::Source>();
        let sources = sources.read_recovered();
        sources
            .get(&source_uuid)
            .cloned()
            .zip(sources.generation(&source_uuid))?
    };
    let wanted_by_name = registration.wanted == Wanted::Named && form == <R::Form as Form>::BASE;
    if !wanted_by_name && !registration.wanted_as_dependency(store, uuid) {
        return None;
    }

    // What the copy is made on, in the order its runner records it.
    let base = ledger.lineage.bases.lock_recovered().get(&uuid).copied();
    let on: Vec<(AssetUUID, &ResidencyRegistration)> = match base {
        Some(base) => vec![(base, registration)],
        None => {
            let mut needed = Vec::new();
            R::needs(&source, &mut needed);
            let mut on: Vec<(AssetUUID, &ResidencyRegistration)> = Vec::new();
            for Needed {
                kind,
                uuid: dependency,
                form: label,
            } in needed
            {
                let Some(maker) = ResidencyRegistration::dependency_of_kind(kind) else {
                    continue;
                };
                let copy = AssetUUID::form_of(dependency, label);
                if !on.iter().any(|(listed, _)| *listed == copy) {
                    on.push((copy, maker));
                }
            }
            on
        }
    };

    let mut with = MadeWith::new();
    let mut on_the_pass = false;
    for (copy, maker) in on {
        if let Some(ticket) = pass.ticket_of(copy) {
            with.push((copy, ticket.as_generation()));
            on_the_pass = true;
        } else {
            with.push((copy, maker.copies.current_copy(store, copy)?));
        }
    }
    if !on_the_pass {
        return None;
    }
    let hold = ledger.off_frame.out.hold(with.clone());
    ledger
        .off_frame
        .in_flight
        .lock_recovered()
        .insert(uuid, (generation, with.clone()));
    Some(
        CopyRequest::of::<R>(uuid, generation, with)
            .held(hold)
            .on_base(base),
    )
}
