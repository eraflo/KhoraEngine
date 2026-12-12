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

//! Copies made off the frame: the runner files them, the `loading` family's
//! work is played by hand, and the boundary lands them.
//!
//! `Kiln` makes its copies off the frame (its copy target is the device);
//! `Hearth`, of the same clay, has no copy target and makes on the frame. Both
//! upload a buffer holding the clay's label to a recording device, and run only
//! in a runtime holding a `Shelf`, the resource naming the clay.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use khora_core::asset::{
    Asset, AssetHandle, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_core::event::Channel;
use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::renderer::api::resource::{BufferDescriptor, BufferId, BufferUsage};
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{CopyTarget, DeviceClass, Residency, ResidencyError};
use khora_core::Runtime;

use super::system;
use crate::assets::{AssetReferenceRegistration, AssetStore, AssetValueRegistration};
use crate::ecs::{AssetRef, Observer, SystemContext, World};
use crate::gpu::tests::device::RecordingDevice;
use crate::gpu::AssetEviction;
use crate::residency::{
    take_in_copies, CopyRequest, ResidencyLedger, ResidencyRegistration, COPY_BACKLOG,
};

khora_core::register_asset_kind!(
    /// A test-only kind: a value a `Shelf` names, its copies made off the frame or on it.
    const CLAY = "residency_runner_clay"
);

/// Clay: its label, uploaded as its copy's bytes, and whether a make refuses it.
#[derive(Debug)]
struct Clay {
    label: &'static str,
    refused: Arc<AtomicBool>,
}

impl Stored for Clay {}

impl Asset for Clay {
    const KIND: AssetKind = CLAY;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

inventory::submit!(AssetValueRegistration::of::<Clay>());

/// A copy on the device: the buffer holding the label it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fired {
    buffer: BufferId,
    label: &'static str,
}

impl Stored for Fired {}

/// The copy `Hearth` makes, of the same clay.
#[derive(Debug)]
struct Baked(Fired);

impl Stored for Baked {}

/// A resource naming clay: what keeps it wanted.
#[derive(serde::Serialize)]
struct Shelf(Vec<AssetRef<Clay>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Shelf>("ResidencyRunnerShelf")
}

/// Returns the device of a runtime holding a shelf: the workshop's.
fn workshop_device(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
    runtime.resources.get::<Shelf>()?;
    runtime
        .backends
        .get::<Arc<dyn GraphicsDevice>>()
        .map(|device| &**device)
}

/// Uploads `clay`'s label for `residency`, unless the clay is refused.
fn fire(
    residency: &'static str,
    clay: &Clay,
    device: &dyn GraphicsDevice,
) -> Result<Fired, ResidencyError> {
    if clay.refused.load(Ordering::SeqCst) {
        return Err(ResidencyError::refused(
            residency,
            format!("`{}` is refused", clay.label),
        ));
    }
    let buffer = device
        .create_buffer_with_data(
            &BufferDescriptor {
                label: Some(clay.label.into()),
                size: clay.label.len() as u64,
                usage: BufferUsage::VERTEX,
                mapped_at_creation: false,
            },
            clay.label.as_bytes(),
        )
        .map_err(|error| ResidencyError::refused(residency, format!("{error:?}")))?;
    Ok(Fired {
        buffer,
        label: clay.label,
    })
}

/// Gives `fired`'s buffer back to `device`.
fn quench(residency: &'static str, fired: &Fired, device: &dyn GraphicsDevice) {
    if let Err(error) = device.destroy_buffer(fired.buffer) {
        log::warn!("{residency}: releasing a buffer failed: {error:?}");
    }
}

/// Clay fired off the frame, on the device its copy target gives.
struct Kiln;

impl Residency for Kiln {
    const NAME: &'static str = "residency_runner_kiln";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Clay;
    type Resident = Fired;
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        workshop_device(runtime)
    }

    fn copy_target<'a>(from: &CopyTarget<'a>) -> Option<&'a dyn GraphicsDevice> {
        Some(from.device)
    }

    fn make(clay: &Clay, device: &mut &dyn GraphicsDevice) -> Result<Fired, ResidencyError> {
        fire(Self::NAME, clay, *device)
    }

    fn release(fired: &Fired, device: &mut &dyn GraphicsDevice) {
        quench(Self::NAME, fired, *device);
    }
}

crate::register_residency!(Kiln, wanted = Named);

/// Clay baked on the frame: no copy target, as a target the frame locks.
struct Hearth;

impl Residency for Hearth {
    const NAME: &'static str = "residency_runner_hearth";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Clay;
    type Resident = Baked;
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        workshop_device(runtime)
    }

    fn make(clay: &Clay, device: &mut &dyn GraphicsDevice) -> Result<Baked, ResidencyError> {
        fire(Self::NAME, clay, *device).map(Baked)
    }

    fn release(baked: &Baked, device: &mut &dyn GraphicsDevice) {
        quench(Self::NAME, &baked.0, *device);
    }
}

crate::register_residency!(Hearth, wanted = Named);

/// A world and a runtime holding the asset store, a recording device, the
/// reserve and a shelf; the `loading` family's copy work played by hand.
struct Workshop {
    store: AssetStore,
    device: Arc<RecordingDevice>,
    reserve: Reserve,
    runtime: Runtime,
    world: World,
}

impl Workshop {
    /// A workshop whose shelf names `named`, holding the copy channel: copies are made off the frame.
    fn new(named: &[AssetUUID]) -> Self {
        let mut shop = Self::without_channel(named);
        shop.runtime.resources.insert(CopyRequest::channel());
        shop
    }

    /// A workshop whose shelf names `named`, with no copy channel: copies are made on the frame.
    fn without_channel(named: &[AssetUUID]) -> Self {
        let store = AssetStore::new();
        let device = Arc::new(RecordingDevice::default());
        let reserve = Reserve::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(reserve.clone());
        runtime.resources.insert(Shelf(
            named.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
        runtime
            .backends
            .insert(Arc::clone(&device) as Arc<dyn GraphicsDevice>);
        Self {
            store,
            device,
            reserve,
            runtime,
            world: World::new(),
        }
    }

    /// The channel the runner files its copy requests on.
    fn channel(&self) -> &Channel<CopyRequest> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest>>()
            .expect("the workshop holds the copy channel")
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
    }

    /// Lands clay labelled `label` under `uuid`; returns its refusal flag, lowered.
    fn land(&self, uuid: AssetUUID, label: &'static str) -> Arc<AtomicBool> {
        let refused = Arc::new(AtomicBool::new(false));
        self.store
            .store::<Clay>()
            .write()
            .expect("the clay store")
            .insert(
                uuid,
                AssetHandle::new(Clay {
                    label,
                    refused: Arc::clone(&refused),
                }),
            );
        refused
    }

    /// Takes the clay held under `uuid` out of the store.
    fn remove(&self, uuid: AssetUUID) {
        self.store
            .store::<Clay>()
            .write()
            .expect("the clay store")
            .remove(&uuid);
    }

    /// The generation of the clay held under `uuid`.
    fn generation(&self, uuid: AssetUUID) -> u64 {
        self.store
            .store::<Clay>()
            .read()
            .expect("the clay store")
            .generation(&uuid)
            .expect("the store holds the clay")
    }

    /// Takes every copy request the runner filed, as the `loading` family's copy work does.
    fn filed(&self) -> Vec<CopyRequest> {
        self.channel().drain()
    }

    /// Makes each request off the frame, as the copy work does, staged under its lease.
    fn make(&self, requests: Vec<CopyRequest>) -> Staging {
        let device: &dyn GraphicsDevice = &*self.device;
        let mut staging = Staging::new();
        for request in requests {
            let registration = ResidencyRegistration::named(request.residency)
                .expect("a request names a registered residency");
            let (made, lease) =
                (registration.make_off_frame)(&self.store, &CopyTarget { device }, request);
            match lease {
                Some(lease) => staging.stage_while(vec![made], lease),
                None => staging.stage(vec![made]),
            }
        }
        staging
    }

    /// Receives a run's staging into the reserve, as a frame start does.
    fn receive(&self, staging: Staging) {
        self.reserve.receive(staging);
    }

    /// Lands what the reserve holds, as the frame's boundary does.
    fn intake(&self) {
        take_in_copies(&self.runtime);
    }

    /// Plays one whole trip of the filed requests: made off the frame, received, landed.
    fn fire_filed(&self) {
        let staging = self.make(self.filed());
        self.receive(staging);
        self.intake();
    }

    /// The copy `Kiln` holds for `uuid`.
    fn copy(&self, uuid: AssetUUID) -> Option<Fired> {
        self.store
            .store::<Fired>()
            .read()
            .expect("the kiln's copies")
            .get(&uuid)
            .map(|copy| **copy)
    }

    /// The copy `Hearth` holds for `uuid`.
    fn baked(&self, uuid: AssetUUID) -> Option<Fired> {
        self.store
            .store::<Baked>()
            .read()
            .expect("the hearth's copies")
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// How many buffers were uploaded holding `label`.
    fn uploads_of(&self, label: &str) -> usize {
        self.device.uploads_of(label.as_bytes())
    }

    /// Whether the buffer of `copy` was given back to the device.
    fn released(&self, copy: Fired) -> bool {
        self.device.destroyed_buffers().contains(&copy.buffer)
    }

    /// Whether a buffer uploaded holding `label` was given back to the device.
    fn released_made_of(&self, label: &str) -> bool {
        self.device
            .destroyed_buffers()
            .iter()
            .any(|buffer| self.device.data_of(*buffer).as_deref() == Some(label.as_bytes()))
    }

    /// The end-of-frame maintenance.
    fn maintenance(&self) {
        AssetEviction::new().tick(&self.world, &self.runtime);
    }

    /// What the runner keeps about the kiln's copies.
    fn ledger(&self) -> Arc<ResidencyLedger<Kiln>> {
        self.store.ledger::<ResidencyLedger<Kiln>>()
    }
}

/// Returns the uuid of each request of `filed`, in order.
fn uuids(filed: &[CopyRequest]) -> Vec<AssetUUID> {
    filed.iter().map(|request| request.uuid).collect()
}

/// **A copy is made off the frame and lands at the boundary.**
///
/// The runner's run files one request for the source's generation and makes
/// nothing; the copy is made when the work is done, stored only once the
/// boundary takes it in, and not filed again once it is current.
#[test]
fn a_copy_is_made_off_the_frame_and_lands_at_the_boundary() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");

    shop.run(Kiln::NAME);
    assert_eq!(shop.uploads_of("oak"), 0, "the frame makes no copy");
    assert_eq!(shop.copy(oak), None);
    let filed = shop.filed();
    assert_eq!(
        filed,
        vec![CopyRequest {
            uuid: oak,
            residency: Kiln::NAME,
            generation: shop.generation(oak),
            with: Vec::new(),
        }],
        "one request, for the source's generation"
    );

    let staging = shop.make(filed);
    assert_eq!(shop.uploads_of("oak"), 1, "made off the frame");
    shop.receive(staging);
    assert_eq!(shop.copy(oak), None, "not stored before the boundary");

    shop.intake();
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak"),
        "stored at the boundary"
    );

    shop.run(Kiln::NAME);
    assert!(shop.filed().is_empty(), "a landed copy is current");
    assert_eq!(shop.uploads_of("oak"), 1, "made once");
}

/// **The current copy stays until its replacement lands.**
///
/// A replaced source files a new copy; until the boundary takes that one in,
/// the store keeps the old copy, which is then retired and released at the
/// next maintenance, after the frame's render.
#[test]
fn the_current_copy_stays_until_its_replacement_lands() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak v1");
    shop.run(Kiln::NAME);
    shop.fire_filed();
    let Some(first) = shop.copy(oak) else {
        panic!("the premise: the first copy landed");
    };

    shop.land(oak, "oak v2");
    shop.run(Kiln::NAME);
    assert_eq!(
        shop.copy(oak),
        Some(first),
        "the run that files the replacement keeps the current copy"
    );
    let staging = shop.make(shop.filed());
    shop.receive(staging);
    assert_eq!(shop.copy(oak), Some(first), "kept until the boundary");

    shop.intake();
    let Some(second) = shop.copy(oak) else {
        panic!("the replacement landed");
    };
    assert_eq!(second.label, "oak v2");
    assert!(
        !shop.released(first),
        "the replaced copy outlives the boundary: the frame's render may read it"
    );
    assert_eq!(
        shop.ledger().retired_count(),
        1,
        "it waits for the maintenance"
    );

    shop.maintenance();
    assert!(shop.released(first), "released at the maintenance");
    assert!(!shop.released(second), "the new copy stays");
}

/// **A copy is filed once per source generation.**
///
/// While a copy is in flight, the runs that follow file nothing more for it;
/// a new generation of the source files again, once.
#[test]
fn a_copy_is_filed_once_per_source_generation() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak v1");
    let first = shop.generation(oak);

    shop.run(Kiln::NAME);
    let filed = shop.filed();
    assert_eq!(
        filed
            .iter()
            .map(|request| request.generation)
            .collect::<Vec<_>>(),
        vec![first],
        "one request for the first generation"
    );

    shop.run(Kiln::NAME);
    shop.run(Kiln::NAME);
    assert!(
        shop.filed().is_empty(),
        "nothing filed again while the copy is in flight"
    );

    shop.land(oak, "oak v2");
    let second = shop.generation(oak);
    shop.run(Kiln::NAME);
    assert_eq!(
        shop.filed()
            .iter()
            .map(|request| request.generation)
            .collect::<Vec<_>>(),
        vec![second],
        "a new generation files again, once"
    );
    assert_eq!(
        shop.uploads_of("oak v1") + shop.uploads_of("oak v2"),
        0,
        "nothing made on the frame"
    );
}

/// **A copy of a replaced source is retired, never stored.**
///
/// The source is replaced while its copy is made: the copy's lease breaks
/// when the frame start receives it, so it is abandoned. It never reaches the
/// store, waits in the retired copies and is released at the maintenance;
/// the next run files the replacing source.
#[test]
fn a_copy_of_a_replaced_source_is_retired_never_stored() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak v1");
    shop.run(Kiln::NAME);
    let staging = shop.make(shop.filed());
    assert_eq!(
        shop.uploads_of("oak v1"),
        1,
        "the premise: made off the frame"
    );

    shop.land(oak, "oak v2");
    let second = shop.generation(oak);
    shop.receive(staging);
    shop.intake();
    assert_eq!(
        shop.copy(oak),
        None,
        "a copy of a replaced source is never stored"
    );
    assert_eq!(
        shop.ledger().retired_count(),
        1,
        "it is retired, for the maintenance"
    );
    assert!(
        !shop.released_made_of("oak v1"),
        "not released before the maintenance"
    );

    shop.maintenance();
    assert!(
        shop.released_made_of("oak v1"),
        "released at the maintenance"
    );

    shop.run(Kiln::NAME);
    let filed = shop.filed();
    assert_eq!(
        filed
            .iter()
            .map(|request| request.generation)
            .collect::<Vec<_>>(),
        vec![second],
        "the replacing source is filed"
    );
    let staging = shop.make(filed);
    shop.receive(staging);
    shop.intake();
    assert_eq!(shop.copy(oak).map(|copy| copy.label), Some("oak v2"));
}

/// **A copy landing after its source went is retired.**
///
/// The source goes between the frame start that received the copy and the
/// boundary: the copy is not stored, is released at the maintenance, and
/// nothing is filed for it again.
#[test]
fn a_copy_landing_after_its_source_went_is_retired() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");
    shop.run(Kiln::NAME);
    let staging = shop.make(shop.filed());
    shop.receive(staging);

    shop.remove(oak);
    shop.intake();
    assert_eq!(shop.copy(oak), None, "no copy of a source gone");
    assert_eq!(shop.ledger().retired_count(), 1, "it is retired");

    shop.maintenance();
    assert!(shop.released_made_of("oak"), "released at the maintenance");
    shop.run(Kiln::NAME);
    assert!(shop.filed().is_empty(), "nothing filed for a source gone");
}

/// **A refused off-frame copy is tried again.**
///
/// The make refuses the source: the boundary stores nothing, and the next
/// run files it again, with nothing arriving between; once the make accepts
/// it, the copy lands.
#[test]
fn a_refused_off_frame_copy_is_retried() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    let refused = shop.land(oak, "oak");
    refused.store(true, Ordering::SeqCst);
    shop.run(Kiln::NAME);
    shop.fire_filed();
    assert_eq!(shop.copy(oak), None, "a refused make stores nothing");
    assert_eq!(shop.uploads_of("oak"), 0);

    shop.run(Kiln::NAME);
    let again = shop.filed();
    assert_eq!(uuids(&again), vec![oak], "filed again on the next run");

    refused.store(false, Ordering::SeqCst);
    let staging = shop.make(again);
    shop.receive(staging);
    shop.intake();
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak"),
        "made once the make accepts it"
    );
}

/// **A full copy channel files again on the next run.**
///
/// The channel holds [`COPY_BACKLOG`] requests already: the run's request is
/// refused, and nothing is made on the frame in its place. Once the channel
/// is emptied, the next run files it.
#[test]
fn a_full_copy_channel_files_again_next_run() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    for index in 0..COPY_BACKLOG {
        shop.channel().send(CopyRequest {
            uuid: AssetUUID::new_v5(&format!("clay/filler/{index}")),
            residency: "residency_runner_nobody",
            generation: 0,
            with: Vec::new(),
        });
    }
    shop.land(oak, "oak");

    shop.run(Kiln::NAME);
    let held = shop.filed();
    assert_eq!(held.len(), COPY_BACKLOG, "the channel was full");
    assert!(
        !uuids(&held).contains(&oak),
        "the request the full channel refused is not held"
    );
    assert_eq!(
        shop.uploads_of("oak"),
        0,
        "nothing made on the frame instead"
    );

    shop.run(Kiln::NAME);
    assert_eq!(
        uuids(&shop.filed()),
        vec![oak],
        "filed again on the next run"
    );
}

/// **Without the copy channel, copies are made on the frame.**
///
/// A runtime no `loading` family serves holds no channel: the run makes the
/// copy itself, once, and the boundary leaves it in the store.
#[test]
fn without_the_copy_channel_copies_are_made_on_the_frame() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::without_channel(&[oak]);
    shop.land(oak, "oak");

    shop.run(Kiln::NAME);
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak"),
        "made and stored by the run"
    );

    shop.intake();
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak"),
        "the boundary leaves a copy made on the frame"
    );
    shop.run(Kiln::NAME);
    assert_eq!(shop.uploads_of("oak"), 1, "made once");
}

/// **A residency with no copy target makes on the frame**, though the
/// runtime holds the copy channel: nothing is filed for it.
#[test]
fn a_residency_with_no_copy_target_makes_on_the_frame() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");

    shop.run(Hearth::NAME);

    assert_eq!(
        shop.baked(oak).map(|copy| copy.label),
        Some("oak"),
        "made and stored by the run"
    );
    assert!(shop.filed().is_empty(), "nothing filed");
}
