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

//! Tests of the residency runner, by behaviour, over two test-only residencies.
//!
//! `Leaf` copies only what a `Branch` depends on; `Branch` copies what
//! something names, and its source names leaves. Both make on a `Bench`, a
//! resource recording every make, refusal and release: without it in the
//! runtime they have no target, so they do nothing in any other test.

mod chaining;
mod dependencies;
mod eviction;
mod forms;
mod holding;
mod making;
mod naming;
mod off_the_frame;
mod off_the_frame_dependencies;
mod reclaiming;
mod shed_sources;
mod superseding;

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::asset::{
    Asset, AssetHandle, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::script::{ErgonType, ScriptValue};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use crate::assets::AssetEviction;
use crate::assets::{
    AssetReferenceRegistration, AssetStore, AssetValueRegistration, ARRIVALS_KEPT,
};
use crate::ecs::{
    AssetRef, ComponentKey, ComponentProvenance, DataSystemRegistration, FieldKind, Observer,
    PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain, SystemContext, Transform,
    World,
};
use crate::gpu::tests::free_unnamed_at_once;
use crate::residency::ResidencyLedger;

khora_core::register_asset_kind!(
    /// A test-only kind: a value only what depends on it wants a copy of.
    const LEAF = "residency_runner_leaf"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a value something names, which names leaves.
    const BRANCH = "residency_runner_branch"
);

/// A leaf: its label, and a marker its copies alive are counted by.
#[derive(Debug)]
struct LeafSource {
    label: &'static str,
    #[expect(
        dead_code,
        reason = "held, never read: a test reads its strong count to count the sources alive"
    )]
    alive: Arc<()>,
}

impl Stored for LeafSource {}

impl Asset for LeafSource {
    const KIND: AssetKind = LEAF;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

/// A branch: its label, the leaves it cannot be made without, and a marker.
#[derive(Debug)]
struct BranchSource {
    label: &'static str,
    leaves: Vec<AssetUUID>,
    #[expect(
        dead_code,
        reason = "held, never read: a test reads its strong count to count the sources alive"
    )]
    alive: Arc<()>,
}

impl Stored for BranchSource {}

impl Asset for BranchSource {
    const KIND: AssetKind = BRANCH;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.extend(
            self.leaves
                .iter()
                .map(|leaf| NamedAsset::asset(*leaf, LEAF)),
        );
    }
}

inventory::submit!(AssetValueRegistration::of::<LeafSource>());
inventory::submit!(AssetValueRegistration::of::<BranchSource>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<LeafSource>(
    "residency_runner_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<BranchSource>(
    "residency_runner_tests",
    crate::residency::Wanted::Named
));

/// A copy made on the bench: its id there, and the label of the source it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Made {
    id: u64,
    label: &'static str,
}

/// The device copy of a leaf.
#[derive(Debug)]
struct LeafCopy(Made);

impl Stored for LeafCopy {}

/// The device copy of a branch.
#[derive(Debug)]
struct BranchCopy(Made);

impl Stored for BranchCopy {}

/// What the bench was asked, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// A copy was made by `residency`.
    Made { residency: &'static str, copy: Made },
    /// The make of the source labelled `label` was refused.
    Refused {
        residency: &'static str,
        label: &'static str,
    },
    /// A copy was released by `residency`.
    Released { residency: &'static str, copy: Made },
}

/// A recording target: makes every copy but those of a refused label, and logs it all.
#[derive(Debug, Default)]
struct Bench {
    next_id: AtomicU64,
    events: Mutex<Vec<Event>>,
    refused: Mutex<HashSet<&'static str>>,
}

impl Bench {
    /// Makes the copy of the source labelled `label` for `residency`, unless that label is refused.
    fn make(&self, residency: &'static str, label: &'static str) -> Result<Made, ResidencyError> {
        if self.refused.lock_recovered().contains(label) {
            self.events
                .lock_recovered()
                .push(Event::Refused { residency, label });
            return Err(ResidencyError::refused(
                residency,
                format!("the bench refuses `{label}`"),
            ));
        }
        let copy = Made {
            id: self.next_id.fetch_add(1, Ordering::Relaxed) + 1,
            label,
        };
        self.events
            .lock_recovered()
            .push(Event::Made { residency, copy });
        Ok(copy)
    }

    /// Records that `residency` released `copy`.
    fn release(&self, residency: &'static str, copy: Made) {
        self.events
            .lock_recovered()
            .push(Event::Released { residency, copy });
    }

    /// Refuses every make of the source labelled `label` until [`accept`](Self::accept).
    fn refuse(&self, label: &'static str) {
        self.refused.lock_recovered().insert(label);
    }

    /// Makes the source labelled `label` again.
    fn accept(&self, label: &'static str) {
        self.refused.lock_recovered().remove(label);
    }

    /// Returns every event so far.
    fn events(&self) -> Vec<Event> {
        self.events.lock_recovered().clone()
    }

    /// Returns how many makes of the source labelled `label` were tried, made or refused.
    fn attempts_of(&self, label: &'static str) -> usize {
        self.events()
            .iter()
            .filter(|event| match event {
                Event::Made { copy, .. } => copy.label == label,
                Event::Refused { label: refused, .. } => *refused == label,
                Event::Released { .. } => false,
            })
            .count()
    }

    /// Returns the copies `residency` released, in order.
    fn released(&self, residency: &'static str) -> Vec<Made> {
        Self::released_in(&self.events(), residency)
    }

    /// Returns the copies `residency` released among `events`, in order.
    fn released_in(events: &[Event], residency: &'static str) -> Vec<Made> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::Released {
                    residency: by,
                    copy,
                } if *by == residency => Some(*copy),
                _ => None,
            })
            .collect()
    }
}

/// A leaf on the bench: copied only for what a branch depends on.
struct Leaf;

impl Residency for Leaf {
    const NAME: &'static str = "residency_runner_leaf";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = LeafSource;
    type Resident = LeafCopy;
    type Form = ();
    type Target<'a> = &'a Bench;

    fn target(runtime: &Runtime) -> Option<&Bench> {
        runtime.resources.get::<Bench>()
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        source: &LeafSource,
        _form: (),
        bench: &mut &Bench,
    ) -> Result<LeafCopy, ResidencyError> {
        bench.make(Self::NAME, source.label).map(LeafCopy)
    }

    fn release(copy: &LeafCopy, bench: &mut &Bench) {
        bench.release(Self::NAME, copy.0);
    }
}

crate::register_residency!(Leaf, wanted = Dependency);

/// A branch on the bench: copied for what something names, after the leaves it depends on.
struct Branch;

impl Residency for Branch {
    const NAME: &'static str = "residency_runner_branch";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = BranchSource;
    type Resident = BranchCopy;
    type Form = ();
    type Target<'a> = &'a Bench;

    fn target(runtime: &Runtime) -> Option<&Bench> {
        runtime.resources.get::<Bench>()
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        source: &BranchSource,
        _form: (),
        bench: &mut &Bench,
    ) -> Result<BranchCopy, ResidencyError> {
        bench.make(Self::NAME, source.label).map(BranchCopy)
    }

    fn release(copy: &BranchCopy, bench: &mut &Bench) {
        bench.release(Self::NAME, copy.0);
    }
}

crate::register_residency!(Branch, wanted = Named, after = [Leaf::NAME]);

/// A resource naming branches.
#[derive(serde::Serialize)]
struct Grove(Vec<AssetRef<BranchSource>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Grove>("ResidencyRunnerGrove")
}

/// The registered data system called `name`.
fn system(name: &'static str) -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is registered"))
}

/// Declares `Holder { Branch? branch; }` in `world`, a script's component; returns its key.
fn declare_holder(world: &mut World) -> ComponentKey {
    let ty = ErgonType::Optional(Box::new(ErgonType::Asset(BRANCH)));
    let layout = PackedLayout::typed(
        vec![PackedField {
            name: "branch".to_owned(),
            kind: FieldKind::of(&ty),
            default: ScriptValue::Null,
        }],
        vec![ty],
    )
    .expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "ResidencyRunnerHolder".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("`Holder` registers")
}

/// Asserts that the uses count `R`'s ledger in `store` keeps equals its recount from the copies themselves.
fn assert_uses_agree<R: Residency>(store: &AssetStore) {
    let ledger = store.ledger::<ResidencyLedger<R>>();
    assert_eq!(
        ledger.lineage.counted_uses(),
        ledger.recounted_uses(),
        "the uses count of `{}` drifted from its recount",
        R::NAME
    );
}

/// A world, a runtime holding the asset store, a bench and a clock, run as the scheduler runs them.
///
/// A copy nothing names is freed by the first maintenance that sees it
/// unnamed, unless a test gives the runtime another [`LivenessConfig`](crate::assets::LivenessConfig).
struct Rig {
    store: AssetStore,
    runtime: Runtime,
    world: World,
    holder: ComponentKey,
}

impl Rig {
    fn new() -> Self {
        let store = AssetStore::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(Bench::default());
        free_unnamed_at_once(&mut runtime);
        let mut world = World::new();
        let holder = declare_holder(&mut world);
        Self {
            store,
            runtime,
            world,
            holder,
        }
    }

    fn bench(&self) -> &Bench {
        self.runtime
            .resources
            .get::<Bench>()
            .expect("the rig holds a bench")
    }

    /// Runs the data system `name` once: handed the tick of its last run, its writes stamped with this one.
    fn run(&mut self, name: &'static str) {
        let observer = Observer::DataSystem(name);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let tick = self.world.begin_run();
        let mut deck = OutputDeck::new();
        (system(name).run)(&mut self.world, &self.runtime, &mut deck, ctx);
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
        self.assert_uses_agree();
    }

    /// Asserts that the uses count of the leaves' and the branches' ledgers equals its recount.
    fn assert_uses_agree(&self) {
        assert_uses_agree::<Leaf>(&self.store);
        assert_uses_agree::<Branch>(&self.store);
    }

    /// Advances the real clock the eviction reads by `seconds`.
    fn advance_real(&self, seconds: f64) {
        self.runtime
            .resources
            .get::<khora_core::time::SharedTime>()
            .expect("the rig holds a clock")
            .write_recovered()
            .advance_real_seconds(seconds);
    }

    /// One frame of the residencies, in their order: leaves, then branches.
    fn frame(&mut self) {
        self.run(Leaf::NAME);
        self.run(Branch::NAME);
    }

    /// Runs `count` frames.
    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    /// The end-of-frame maintenance, by a fresh eviction; returns how many it freed.
    fn maintenance(&self) -> usize {
        self.maintenance_with(&mut AssetEviction::new())
    }

    /// The end-of-frame maintenance, by `eviction`; returns how many it freed.
    fn maintenance_with(&self, eviction: &mut AssetEviction) -> usize {
        eviction.tick(&self.world, &self.runtime);
        self.assert_uses_agree();
        eviction.last_evicted_count()
    }

    /// Spawns an entity whose script field names the branch `branch`.
    fn name(&mut self, branch: AssetUUID) -> EntityId {
        let entity = self.world.spawn(Transform::identity());
        self.world
            .add_runtime_component(
                entity,
                self.holder,
                &ScriptValue::Struct(vec![(
                    "branch".to_owned(),
                    ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                        khora_core::asset::NamedAsset::asset(branch, BRANCH),
                    )),
                )]),
            )
            .expect("`Holder` attaches");
        entity
    }

    /// Lands a leaf labelled `label` under `uuid`; returns the marker it holds.
    fn land_leaf(&self, uuid: AssetUUID, label: &'static str) -> Arc<()> {
        let alive = Arc::new(());
        self.store
            .store::<LeafSource>()
            .write()
            .expect("the leaf store")
            .insert(
                uuid,
                AssetHandle::new(LeafSource {
                    label,
                    alive: Arc::clone(&alive),
                }),
            );
        alive
    }

    /// Lands a branch labelled `label`, naming `leaves`, under `uuid`; returns the marker it holds.
    fn land_branch(&self, uuid: AssetUUID, label: &'static str, leaves: &[AssetUUID]) -> Arc<()> {
        let alive = Arc::new(());
        self.store
            .store::<BranchSource>()
            .write()
            .expect("the branch store")
            .insert(
                uuid,
                AssetHandle::new(BranchSource {
                    label,
                    leaves: leaves.to_vec(),
                    alive: Arc::clone(&alive),
                }),
            );
        alive
    }

    /// Takes the leaf held under `uuid` out of the store.
    fn remove_leaf(&self, uuid: AssetUUID) {
        self.store
            .store::<LeafSource>()
            .write()
            .expect("the leaf store")
            .remove(&uuid);
    }

    /// Takes the branch held under `uuid` out of the store.
    fn remove_branch(&self, uuid: AssetUUID) {
        self.store
            .store::<BranchSource>()
            .write()
            .expect("the branch store")
            .remove(&uuid);
    }

    /// Stores a branch under `uuid` more times than the journal keeps, so the next run reads a resync.
    fn overflow_branches(&self, uuid: AssetUUID) {
        let branches = self.store.store::<BranchSource>();
        let mut branches = branches.write().expect("the branch store");
        for _ in 0..=ARRIVALS_KEPT {
            branches.insert(
                uuid,
                AssetHandle::new(BranchSource {
                    label: "busy",
                    leaves: Vec::new(),
                    alive: Arc::new(()),
                }),
            );
        }
    }

    /// The copy the store holds for the leaf `uuid`.
    fn leaf_copy(&self, uuid: AssetUUID) -> Option<Made> {
        self.store
            .store::<LeafCopy>()
            .read()
            .expect("the leaf copies")
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// The copy the store holds for the branch `uuid`.
    fn branch_copy(&self, uuid: AssetUUID) -> Option<Made> {
        self.store
            .store::<BranchCopy>()
            .read()
            .expect("the branch copies")
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// What the runner keeps about the branches' copies.
    fn branch_ledger(&self) -> Arc<ResidencyLedger<Branch>> {
        self.store.ledger::<ResidencyLedger<Branch>>()
    }
}
