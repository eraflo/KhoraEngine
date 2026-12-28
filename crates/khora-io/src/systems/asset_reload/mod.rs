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

//! The asset reload: every copy the engine took of a changed asset, of every
//! kind, replaced under the same uuid in the asset store.
//!
//! Only what something names is decoded again: what the world's references
//! name, and what the copies they name name in turn. The new value is decoded
//! off the frame; until it lands, the last good copy keeps serving. An asset
//! the index says is gone is dropped at once, named or not. The store's
//! arrivals tell the residencies, which make the GPU copies again. The stamps
//! the live imprints were laid from are told apart: `imprint_follow` reads them.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetUUID, NamedAsset};
use khora_core::lane::OutputDeck;
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::assets::{AssetValueRegistration, SharedNamedIndex};
use khora_data::ecs::{DataSystemRegistration, SystemContext, TickPhase, World};
use khora_data::scene::StampRevisions;
use khora_data::AssetStore;

use crate::asset::{AssetService, RequestState};

fn asset_reload_system(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    let Some(service) = runtime.services.get::<Arc<Mutex<AssetService>>>() else {
        return;
    };
    // Steady state: one lock, an empty stream and nothing being decoded.
    // The assets changed before whose new value had not landed are looked
    // at again with the new changes.
    let revisions = runtime.resources.get::<Arc<StampRevisions>>();
    let known = revisions.map_or_else(Vec::new, |revisions| revisions.known());
    let changed = {
        let mut svc = service.lock_recovered();
        let mut changed = svc.take_changes();
        let (stamps, reindexed) = svc.take_changed_stamps(known, &changed);
        if let Some(revisions) = revisions {
            revisions.note_changed(stamps);
            // A stamp the index lacked may be listed now.
            if reindexed {
                revisions.retry_refused();
            }
        }
        changed.extend(svc.take_reloading());
        changed
    };
    if changed.is_empty() {
        return;
    }
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return;
    };

    // Every copy held, or shed, of a changed asset, by kind.
    let held: Vec<(AssetUUID, &'static AssetValueRegistration)> = changed
        .iter()
        .flat_map(|uuid| {
            inventory::iter::<AssetValueRegistration>
                .into_iter()
                .filter(|binding| (binding.holds)(store, *uuid) || (binding.is_shed)(store, *uuid))
                .map(|binding| (*uuid, binding))
        })
        .collect();
    let named = (!held.is_empty()).then(|| {
        store
            .ledger::<SharedNamedIndex>()
            .named(world, runtime, store)
    });

    let mut svc = service.lock_recovered();
    let mut pending = HashSet::new();
    for (uuid, binding) in &held {
        let (uuid, type_id) = (*uuid, (binding.value)());
        // Removed from the project: the index says so, nothing to decode.
        if svc.gone_from_index(&uuid) {
            log::info!("asset_reload: asset {uuid:?} is gone, its copies are dropped");
            (binding.remove)(store, uuid);
            svc.settle_meanwhile(uuid, type_id);
            continue;
        }
        // Nothing names it: it is decoded afresh when a reference names it
        // again. A copy another project's service served is no last good copy
        // of this project's asset: it goes.
        if !named
            .as_ref()
            .is_some_and(|named| named.names(uuid, binding.kind))
        {
            if svc.is_inherited(&uuid) {
                (binding.remove)(store, uuid);
            }
            svc.settle_meanwhile(uuid, type_id);
            continue;
        }
        match svc.decode_named(NamedAsset::asset(uuid, binding.kind)) {
            RequestState::Ready => {}
            RequestState::Pending => {
                pending.insert(uuid);
                // A reference resolved meanwhile is served what the engine
                // already shows.
                svc.serve_meanwhile(uuid, type_id);
                continue;
            }
            // The decode failed: a part its container stopped holding is
            // gone; anything else was caught mid-write.
            RequestState::Failed if svc.is_gone(&uuid) => {
                log::error!("asset_reload: asset {uuid:?} is gone, its copies are dropped");
                (binding.remove)(store, uuid);
            }
            RequestState::Failed => {
                if svc.keep_held(uuid, type_id) {
                    log::warn!(
                        "asset_reload: asset {uuid:?} changed but did not decode, the last good                          copy stays until it changes again"
                    );
                } else {
                    // The copy came from a service this one replaced: no
                    // last good copy of this project's asset.
                    log::error!(
                        "asset_reload: asset {uuid:?} did not decode and the copy held came from                          another project, so it is dropped"
                    );
                    (binding.remove)(store, uuid);
                }
            }
        }
        svc.settle_meanwhile(uuid, type_id);
    }

    // A changed asset of which no copy is held: nothing to serve meanwhile.
    for uuid in &changed {
        if held.iter().any(|(held, _)| held == uuid) {
            continue;
        }
        for binding in inventory::iter::<AssetValueRegistration> {
            svc.settle_meanwhile(*uuid, (binding.value)());
        }
    }

    // What is still being decoded is looked at again on the next pass.
    if !pending.is_empty() {
        svc.keep_reloading(pending);
    }
}

inventory::submit! {
    DataSystemRegistration {
        name: "asset_reload",
        phase: TickPhase::PreExtract,
        run: asset_reload_system,
        // Lower than `asset_resolver` (order_hint -5): the copies are refreshed
        // before the resolver reads the references and the store's arrivals.
        order_hint: -6,
        runs_after: &[],
        observes: &[],
        role: khora_data::ecs::Role::Upkeep,
    }
}

#[cfg(test)]
mod tests;
