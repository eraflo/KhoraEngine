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

//! The asset resolver: what the references name, asked of the asset service.
//!
//! A reference is a component's field, a resource, a script-declared field or
//! a value in the store. Every local source a reference carries is built into
//! the store as it is read.
//!
//! See the book: concepts/assets.md, "From reference to copy".

mod resolved;

use std::sync::{Arc, Mutex};

use khora_core::asset::{NamedAsset, ReferenceForm};
use khora_core::lane::OutputDeck;
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::assets::{
    declared_references, declared_references_changed, AssetReferenceRegistration,
    AssetValueRegistration, Followed, ReferenceScan,
};
use khora_data::ecs::{DataSystemRegistration, SystemContext, Tick, TickPhase, World};
use khora_data::AssetStore;

use super::ui_asset_resolver;
use crate::asset::AssetService;
use resolved::Resolved;

/// The resolver's name: its `DataSystem`'s, and the reader it reads every
/// kind's store arrivals as.
const ASSET_RESOLVER: &str = "asset_resolver";

fn asset_resolver_system(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    resolve(world, runtime, ctx.since);
    ui_asset_resolver::resolve_ui_fonts(world, runtime);
    ui_asset_resolver::resolve_ui_images(world, runtime);
}

/// Asks for every asset the references changed since `since` name, and the
/// assets the values landed since name; reads every reference on an event.
///
/// An event is a change the asset service announces, a replaced index, a
/// decode abandoned, a request the backlog refused, or a store read that lost
/// arrivals or saw a copy go. A local source a reference carries is built into
/// the store; a value made in code is never asked for. Returns what the run
/// did; does nothing without an asset store.
fn resolve(world: &mut World, runtime: &Runtime, since: Tick) -> Resolved {
    let mut resolved = Resolved::default();
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return resolved;
    };
    let service = runtime.services.get::<Arc<Mutex<AssetService>>>();
    let mut named = Vec::new();

    // The references written since the last run.
    for registration in AssetReferenceRegistration::holders() {
        if let ReferenceScan::Component {
            key, scan_changed, ..
        } = registration.scan
        {
            resolved.rows_read += world.holders_changed_since(key(), since).len();
            scan_changed(world, since, store, &mut named);
        }
    }
    declared_references_changed(world, since, &mut named);

    // What the values that landed since name; a copy gone or arrivals lost
    // leave the store unknown to this reader.
    let mut reconcile = false;
    for binding in inventory::iter::<AssetValueRegistration> {
        let mut followed = Followed::default();
        (binding.follow)(store, ASSET_RESOLVER, &mut followed);
        named.append(&mut followed.dependencies);
        reconcile |= followed.resynced || !followed.gone.is_empty();
    }
    if let Some(service) = service {
        reconcile |= service.lock_recovered().take_reconcile();
    }

    if reconcile {
        resolved.reconciled = true;
        reconcile_all(world, runtime, store, &mut named);
    }
    resolved.requested = ask(named, store, service.map(|service| &**service));
    resolved
}

/// Appends what every holder, every resource, every declared field and every
/// stored value names, building the local sources the store lacks.
fn reconcile_all(
    world: &World,
    runtime: &Runtime,
    store: &AssetStore,
    named: &mut Vec<NamedAsset>,
) {
    for registration in AssetReferenceRegistration::holders() {
        match registration.scan {
            ReferenceScan::Component { scan_changed, .. } => {
                scan_changed(world, Tick(0), store, named);
            }
            ReferenceScan::Resource { scan_building, .. } => scan_building(runtime, store, named),
        }
    }
    declared_references(world, named);
    for binding in inventory::iter::<AssetValueRegistration> {
        (binding.stored_dependencies)(store, named);
    }
}

/// Asks `service` for each asset `named` names once; returns how many it asked.
///
/// The service answers a copy it decoded at once, files a decode once while
/// it is out, and answers a failure until a file changes. A local source is
/// already built; a value made in code the store does not hold is logged:
/// nothing shows it.
fn ask(
    mut named: Vec<NamedAsset>,
    store: &AssetStore,
    service: Option<&Mutex<AssetService>>,
) -> usize {
    if named.is_empty() {
        return 0;
    }
    named.sort_unstable();
    named.dedup();
    let mut asked = 0;
    let mut svc = service.map(LockExt::lock_recovered);
    for asset in named {
        // A kind with no value (a scene) is loaded by whoever reads it, never here.
        if AssetValueRegistration::of_kind(asset.kind).is_none() {
            continue;
        }
        match asset.form {
            ReferenceForm::Local => {}
            ReferenceForm::Made => {
                let held = AssetValueRegistration::of_kind(asset.kind)
                    .is_some_and(|binding| (binding.holds)(store, asset.uuid));
                if !held {
                    log::warn!(
                        "asset_resolver: a {} made in code ({}) the asset store does not hold is \
                         named; nothing shows it",
                        asset.kind,
                        asset.uuid
                    );
                }
            }
            ReferenceForm::Asset => match svc.as_mut() {
                Some(svc) => {
                    svc.request_named(asset);
                    asked += 1;
                }
                None => log::error!(
                    "asset_resolver: no asset service; the {} {} is not loaded",
                    asset.kind,
                    asset.uuid
                ),
            },
        }
    }
    asked
}

inventory::submit! {
    DataSystemRegistration {
        name: ASSET_RESOLVER,
        phase: TickPhase::PreExtract,
        run: asset_resolver_system,
        // Lower than the residencies `gpu_mesh_sync` and `gpu_material_sync`
        // (order_hint 0), which also run after it, so the copies are stored
        // before they are made resident.
        order_hint: -5,
        // A changed asset's copies are replaced before the references are read.
        runs_after: &["asset_reload"],
        // Every holder of references is observed by the world itself.
        observes: &[],
        role: khora_data::ecs::Role::Upkeep,
    }
}

#[cfg(test)]
mod tests;
