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

mod made_missing;
mod resolved;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use khora_core::asset::{NamedAsset, ReferenceForm};
use khora_core::lane::OutputDeck;
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::assets::{
    declared_references, declared_references_changed, AssetPins, AssetReferenceRegistration,
    AssetValueRegistration, Followed, ReferenceScan, Restores,
};
use khora_data::ecs::{DataSystemRegistration, SystemContext, Tick, TickPhase, World};
use khora_data::AssetStore;

use crate::asset::AssetService;
use made_missing::MadeMissing;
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
}

/// Asks for every asset the references changed since `since` name, and the
/// assets the values landed since name; reads every reference on an event.
///
/// An event is a change the asset service announces, a replaced index, a
/// decode abandoned, a request the backlog refused, or a store read that lost
/// arrivals. A copy gone is asked again while something still names it. A
/// local source a reference carries is built into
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

    // What the values that landed since name, and the copies gone; arrivals
    // lost leave the store unknown to this reader.
    let mut reconcile = false;
    let mut gone = HashSet::new();
    for binding in inventory::iter::<AssetValueRegistration> {
        let mut followed = Followed::default();
        (binding.follow)(store, ASSET_RESOLVER, &mut followed);
        named.append(&mut followed.dependencies);
        reconcile |= followed.resynced;
        gone.extend(followed.gone.into_iter().map(|uuid| (uuid, binding.kind)));
    }
    if let Some(service) = service {
        reconcile |= service.lock_recovered().take_reconcile();
    }

    if reconcile {
        resolved.reconciled = true;
        reconcile_all(world, runtime, store, &mut named);
    } else if !gone.is_empty() {
        // A copy gone is asked again only while something still names it, in
        // the form naming it: one freed because nothing did is left gone.
        let mut every = Vec::new();
        reconcile_all(world, runtime, store, &mut every);
        named.extend(
            every
                .into_iter()
                .filter(|asset| gone.contains(&(asset.uuid, asset.kind))),
        );
    }
    restore_shed(world, runtime, store, service.map(|service| &**service));
    let missing = store.ledger::<MadeMissing>();
    resolved.requested = ask(named, store, &missing, service.map(|service| &**service));
    missing.settle(world, runtime, store);
    resolved
}

/// Appends what every holder, resource and declared field names, and what their stored copies name.
///
/// The local sources the store lacks are built. A stored value nothing names
/// is no root: what it names is not appended through it.
fn reconcile_all(
    world: &World,
    runtime: &Runtime,
    store: &AssetStore,
    named: &mut Vec<NamedAsset>,
) {
    let roots = named.len();
    for registration in AssetReferenceRegistration::holders() {
        match registration.scan {
            ReferenceScan::Component { scan_changed, .. } => {
                scan_changed(world, Tick(0), store, named);
            }
            ReferenceScan::Resource { scan_building, .. } => scan_building(runtime, store, named),
        }
    }
    declared_references(world, named);

    let mut seen = HashSet::new();
    let mut next = roots;
    while let Some(asset) = named.get(next).copied() {
        next += 1;
        if !seen.insert((asset.uuid, asset.kind)) {
            continue;
        }
        if let Some(binding) = AssetValueRegistration::of_kind(asset.kind) {
            (binding.dependencies_of)(store, asset.uuid, named);
        }
    }
}

/// Reads again the shed copies a residency asked back.
///
/// A file's copy is decoded again by `service`, put back under its
/// generation while the file did not change; a local source is rebuilt from
/// the reference carrying it, by one read of every reference.
fn restore_shed(
    world: &World,
    runtime: &Runtime,
    store: &AssetStore,
    service: Option<&Mutex<AssetService>>,
) {
    // Left asked while every reference is read: a local source is rebuilt only then.
    let restores = store.ledger::<Restores>();
    let asked = restores.asked();
    if asked.is_empty() {
        return;
    }
    if let Some(service) = service {
        let mut service = service.lock_recovered();
        for (uuid, kind) in &asked {
            service.request_restore(NamedAsset::asset(*uuid, *kind));
        }
    }
    let mut rebuilt = Vec::new();
    reconcile_all(world, runtime, store, &mut rebuilt);
    // A local value no entity carries is built again from the pin keeping its source.
    let pins = store.ledger::<AssetPins>();
    for (uuid, kind) in &asked {
        let shed = AssetValueRegistration::of_kind(*kind)
            .is_some_and(|binding| (binding.is_shed)(store, *uuid));
        if shed {
            pins.rebuild(store, *uuid, *kind);
        }
    }
    restores.take();
}

/// Asks `service` for each asset `named` names once; returns how many it asked.
///
/// The service answers a copy it decoded at once, files a decode once while
/// it is out, and answers a failure until a file changes. A local source is
/// already built; a value made in code the store does not hold is noted in
/// `missing`, reported once: nothing shows it, and nothing reads it again.
fn ask(
    mut named: Vec<NamedAsset>,
    store: &AssetStore,
    missing: &MadeMissing,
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
        let Some(binding) = AssetValueRegistration::of_kind(asset.kind) else {
            continue;
        };
        let held = (binding.holds)(store, asset.uuid);
        match asset.form {
            ReferenceForm::Local => {}
            ReferenceForm::Made => {
                if !held {
                    missing.named(asset.uuid, asset.kind);
                }
            }
            ReferenceForm::Asset => match svc.as_mut() {
                Some(svc) => {
                    svc.request_named(asset);
                    asked += 1;
                }
                // With no service, the store's copy serves (a value made in
                // code, named by a value that names it by uuid alone).
                None if held => {}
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
