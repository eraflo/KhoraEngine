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

//! Copies made off the frame: the runner files them on their device's
//! channel, the device's kind of work is played by hand, and the boundary
//! lands them.
//!
//! `Kiln` makes its copies off the frame on the GPU; `Potter`, of the same
//! clay, off the frame on `Wheel`, a test-only device; `Hearth` makes on the
//! frame. Each uploads a buffer holding the clay's label to a recording
//! device, and runs only in a runtime holding a `Shelf`, the resource naming
//! the clay.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use khora_core::asset::{
    Asset, AssetHandle, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_core::event::Channel;
use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::renderer::api::resource::{BufferDescriptor, BufferId, BufferUsage, SamplerId};
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_testkit::{FakeGpu, FakePipelines, GpuKind};

use super::{assert_uses_agree, system};
use crate::assets::AssetEviction;
use crate::assets::{AssetReferenceRegistration, AssetStore, AssetValueRegistration};
use crate::ecs::{AssetRef, Observer, SystemContext, World};
use crate::gpu::tests::free_unnamed_at_once;
use crate::gpu::SharedSamplers;
use crate::gpu::{Gpu, GpuReach};
use crate::residency::{
    take_in_copies, Copies, CopyDevice, CopyRequest, MadeOffFrame, MadeWith, PendingCopies,
    ResidencyLedger, Ticket, COPY_BACKLOG,
};

khora_core::register_asset_kind!(
    /// A test-only kind: a value a `Shelf` names, its copies made off the frame or on it.
    const CLAY = "residency_runner_clay"
);

/// Clay: its label, uploaded as its copy's bytes, and whether a make refuses it.
#[derive(Debug)]
pub(super) struct Clay {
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

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Clay>(
    "residency_runner_off_the_frame_tests",
    crate::residency::Wanted::Named
));

/// A copy on the device: the buffer holding the label it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fired {
    buffer: BufferId,
    pub(super) label: &'static str,
}

impl Stored for Fired {}

/// The copy `Hearth` makes, of the same clay.
#[derive(Debug)]
struct Baked(Fired);

impl Stored for Baked {}

/// The copy `Potter` makes, of the same clay.
#[derive(Debug)]
struct Thrown(Fired);

impl Stored for Thrown {}

/// A resource naming clay: what keeps it wanted.
#[derive(serde::Serialize)]
pub(super) struct Shelf(pub(super) Vec<AssetRef<Clay>>);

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

/// A test-only device whose copies are made off the frame: what its kind of work reaches is a graphics device.
struct Wheel;

impl CopyDevice for Wheel {
    type Reach<'a> = &'a dyn GraphicsDevice;
    const CLASS: DeviceClass = DeviceClass::Other;
}

/// Clay fired off the frame, on the GPU.
pub(super) struct Kiln;

impl Residency for Kiln {
    const NAME: &'static str = "residency_runner_kiln";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Clay;
    type Resident = Fired;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        workshop_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        clay: &Clay,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<Fired, ResidencyError> {
        fire(Self::NAME, clay, *device)
    }

    fn release(fired: &Fired, device: &mut &dyn GraphicsDevice) {
        quench(Self::NAME, fired, *device);
    }
}

impl MadeOffFrame for Kiln {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

crate::register_residency!(Kiln, wanted = Named, off_frame = Gpu);

/// Clay thrown off the frame, on the `Wheel`.
struct Potter;

impl Residency for Potter {
    const NAME: &'static str = "residency_runner_potter";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Clay;
    type Resident = Thrown;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        workshop_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        clay: &Clay,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<Thrown, ResidencyError> {
        fire(Self::NAME, clay, *device).map(Thrown)
    }

    fn release(thrown: &Thrown, device: &mut &dyn GraphicsDevice) {
        quench(Self::NAME, &thrown.0, *device);
    }
}

impl MadeOffFrame for Potter {
    type Device = Wheel;

    fn copy_target<'a>(
        reach: &&'a dyn GraphicsDevice,
        _copies: Copies<'a>,
    ) -> &'a dyn GraphicsDevice {
        *reach
    }
}

crate::register_residency!(Potter, wanted = Named, off_frame = Wheel);

/// Clay baked on the frame, as a target the frame locks.
struct Hearth;

impl Residency for Hearth {
    const NAME: &'static str = "residency_runner_hearth";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Clay;
    type Resident = Baked;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        workshop_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        clay: &Clay,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<Baked, ResidencyError> {
        fire(Self::NAME, clay, *device).map(Baked)
    }

    fn release(baked: &Baked, device: &mut &dyn GraphicsDevice) {
        quench(Self::NAME, &baked.0, *device);
    }
}

crate::register_residency!(Hearth, wanted = Named);

/// A world and a runtime holding the asset store, the reserve, a shelf and
/// the whole GPU reach — a recording device, a pipeline system and the shared
/// samplers; the GPU's kind of work played by hand, on that reach.
pub(super) struct Workshop {
    store: AssetStore,
    device: FakeGpu,
    pipelines: FakePipelines,
    samplers: SharedSamplers,
    reserve: Reserve,
    pub(super) runtime: Runtime,
    world: World,
}

impl Workshop {
    /// A workshop whose shelf names `named`, holding the GPU's copy channel: its copies are made off the frame.
    pub(super) fn new(named: &[AssetUUID]) -> Self {
        let mut shop = Self::without_channel(named);
        shop.runtime.resources.insert(CopyRequest::<Gpu>::channel());
        shop
    }

    /// A workshop holding the copy channels of both the GPU and the `Wheel`.
    fn with_every_channel(named: &[AssetUUID]) -> Self {
        let mut shop = Self::new(named);
        shop.runtime
            .resources
            .insert(CopyRequest::<Wheel>::channel());
        shop
    }

    /// A workshop whose shelf names `named`, with no copy channel: copies are made on the frame.
    fn without_channel(named: &[AssetUUID]) -> Self {
        let store = AssetStore::new();
        let device = FakeGpu::new();
        let reserve = Reserve::new();
        let samplers = SharedSamplers {
            linear_repeat: SamplerId(7),
        };
        let mut runtime = Runtime::default();
        runtime
            .resources
            .insert(Arc::new(FakePipelines::default()) as Arc<dyn PipelineSystem>);
        runtime.resources.insert(samplers);
        runtime.resources.insert(store.clone());
        runtime.resources.insert(reserve.clone());
        runtime.resources.insert(Shelf(
            named.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
        runtime
            .backends
            .insert(Arc::new(device.clone()) as Arc<dyn GraphicsDevice>);
        free_unnamed_at_once(&mut runtime);
        Self {
            store,
            device,
            pipelines: FakePipelines::default(),
            samplers,
            reserve,
            runtime,
            world: World::new(),
        }
    }

    /// The channel the runner files the GPU's copy requests on.
    fn channel(&self) -> &Channel<CopyRequest<Gpu>> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest<Gpu>>>()
            .expect("the workshop holds the GPU's copy channel")
    }

    /// The channel the runner files the `Wheel`'s copy requests on.
    fn wheel_channel(&self) -> &Channel<CopyRequest<Wheel>> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest<Wheel>>>()
            .expect("the workshop holds the wheel's copy channel")
    }

    /// Runs the data system `name` once: handed the tick of its last run, its writes stamped with this one.
    pub(super) fn run(&mut self, name: &'static str) {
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

    /// Lands clay labelled `label` under `uuid`; returns its refusal flag, lowered.
    pub(super) fn land(&self, uuid: AssetUUID, label: &'static str) -> Arc<AtomicBool> {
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

    /// Takes every GPU copy request the runner filed, as the GPU's kind of work does.
    pub(super) fn filed(&self) -> Vec<CopyRequest<Gpu>> {
        self.channel().drain()
    }

    /// What the GPU's kind of work reaches: the recording device, the pipelines and the samplers.
    fn reach(&self) -> GpuReach<'_> {
        GpuReach {
            device: &self.device,
            pipelines: &self.pipelines,
            samplers: &self.samplers,
        }
    }

    /// Makes each request off the frame by its own make, as the GPU's kind of work does, staged under its lease.
    pub(super) fn make(&self, requests: Vec<CopyRequest<Gpu>>) -> Staging {
        let reach = self.reach();
        let mut staging = Staging::new();
        for request in requests {
            let (made, lease) = request.make(&self.store, &reach);
            match lease {
                Some(lease) => staging.stage_while(made, lease),
                None => staging.stage(made),
            }
        }
        staging
    }

    /// Receives a run's staging into the reserve, as a frame start does.
    pub(super) fn receive(&self, staging: Staging) {
        self.reserve.receive(staging);
    }

    /// Lands what the reserve holds, as the frame's boundary does.
    pub(super) fn intake(&self) {
        take_in_copies(&self.runtime);
        self.assert_uses_agree();
    }

    /// Plays one whole trip of the filed requests: made off the frame, received, landed.
    pub(super) fn fire_filed(&self) {
        let staging = self.make(self.filed());
        self.receive(staging);
        self.intake();
    }

    /// The copy `Kiln` holds for `uuid`.
    pub(super) fn copy(&self, uuid: AssetUUID) -> Option<Fired> {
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

    /// The copy `Potter` holds for `uuid`.
    fn thrown(&self, uuid: AssetUUID) -> Option<Fired> {
        self.store
            .store::<Thrown>()
            .read()
            .expect("the potter's copies")
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// How many buffers were uploaded holding `label`.
    fn uploads_of(&self, label: &str) -> usize {
        let writes = self.device.writes();
        (writes.iter())
            .filter(|write| write.data == label.as_bytes())
            .count()
    }

    /// Whether the buffer of `copy` was given back to the device.
    fn released(&self, copy: Fired) -> bool {
        self.device.is_destroyed(GpuKind::Buffer, copy.buffer.0)
    }

    /// Whether a buffer uploaded holding `label` was given back to the device.
    pub(super) fn released_made_of(&self, label: &str) -> bool {
        let released = self.device.destroyed_of(GpuKind::Buffer);
        (released.into_iter())
            .any(|buffer| self.device.contents(BufferId(buffer)) == label.as_bytes())
    }

    /// The end-of-frame maintenance.
    pub(super) fn maintenance(&self) {
        AssetEviction::new().tick(&self.world, &self.runtime);
        self.assert_uses_agree();
    }

    /// Asserts that the uses count of the kiln's, the potter's and the hearth's ledgers equals its recount.
    pub(super) fn assert_uses_agree(&self) {
        assert_uses_agree::<Kiln>(&self.store);
        assert_uses_agree::<Potter>(&self.store);
        assert_uses_agree::<Hearth>(&self.store);
    }

    /// What the runner keeps about the kiln's copies.
    pub(super) fn ledger(&self) -> Arc<ResidencyLedger<Kiln>> {
        self.store.ledger::<ResidencyLedger<Kiln>>()
    }
}

/// Returns the uuid of each request of `filed`, in order.
fn uuids<D: CopyDevice>(filed: &[CopyRequest<D>]) -> Vec<AssetUUID> {
    filed.iter().map(|request| request.uuid).collect()
}

/// Returns what each request of `filed` names, in order: its uuid, residency, generation and dependencies.
fn described<D: CopyDevice>(
    filed: &[CopyRequest<D>],
) -> Vec<(AssetUUID, &'static str, u64, MadeWith)> {
    filed
        .iter()
        .map(|request| {
            (
                request.uuid,
                request.residency,
                request.generation,
                request.with.clone(),
            )
        })
        .collect()
}

/// Returns how many of the kiln's copies are parked under a ticket handed out after `before` and before `after`.
fn parked_between(shop: &Workshop, before: Ticket, after: Ticket) -> usize {
    let pending = shop.store.ledger::<PendingCopies<Fired>>();
    // Tickets count down: those handed out between the two lie strictly below `before`.
    (after.as_generation() + 1..before.as_generation())
        .filter_map(Ticket::in_place_of)
        .filter(|ticket| pending.get(*ticket).is_some())
        .count()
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
        described(&filed),
        vec![(oak, Kiln::NAME, shop.generation(oak), Vec::new())],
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
/// the store keeps the old copy, which is then superseded and, nothing being
/// made with it, released at the next maintenance, after the frame's render.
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
        shop.ledger().superseded_count(),
        1,
        "it waits for the maintenance, superseded"
    );
    assert_eq!(
        shop.ledger().retired_count(),
        0,
        "a replaced copy is not retired"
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
        shop.channel().send(CopyRequest::<Gpu>::of::<Kiln>(
            AssetUUID::new_v5(&format!("clay/filler/{index}")),
            0,
            Vec::new(),
        ));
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
/// A runtime no device's kind of work serves holds no channel: the run makes
/// the copy itself, once, and the boundary leaves it in the store.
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

/// **With no channel for its device, a copy is made on the frame.**
///
/// The runtime holds the GPU's channel only: `Potter`, made on the `Wheel`,
/// makes its copy in the run, once, and files nothing on the GPU's channel.
#[test]
fn with_no_channel_for_its_device_a_copy_is_made_on_the_frame() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");

    shop.run(Potter::NAME);

    assert_eq!(
        shop.thrown(oak).map(|copy| copy.label),
        Some("oak"),
        "made and stored by the run"
    );
    assert!(
        shop.filed().is_empty(),
        "nothing filed on another device's channel"
    );
    shop.run(Potter::NAME);
    assert_eq!(shop.uploads_of("oak"), 1, "made once");
}

/// **A GPU residency makes on the frame while the GPU reach is not whole.**
///
/// The runtime holds the GPU's channel and the device, but no pipeline
/// system, or no shared samplers: the GPU's kind of work could make nothing,
/// so `Kiln` makes its copy in the run, once, and files nothing.
#[test]
fn a_gpu_residency_makes_on_the_frame_while_the_gpu_reach_is_not_whole() {
    let oak = AssetUUID::new_v5("clay/oak");
    for missing in ["the pipeline system", "the shared samplers"] {
        let mut shop = Workshop::new(&[oak]);
        if missing == "the pipeline system" {
            shop.runtime.resources.remove::<Arc<dyn PipelineSystem>>();
        } else {
            shop.runtime.resources.remove::<SharedSamplers>();
        }
        shop.land(oak, "oak");

        shop.run(Kiln::NAME);

        assert_eq!(
            shop.copy(oak).map(|copy| copy.label),
            Some("oak"),
            "made and stored by the run without {missing}"
        );
        assert!(shop.filed().is_empty(), "nothing filed without {missing}");
        shop.run(Kiln::NAME);
        assert_eq!(shop.uploads_of("oak"), 1, "made once without {missing}");
    }
}

/// **A residency made on the frame files nothing**, though the runtime holds
/// a copy channel for every device: `Hearth` makes its copy in the run.
#[test]
fn a_residency_made_on_the_frame_files_nothing() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::with_every_channel(&[oak]);
    shop.land(oak, "oak");

    shop.run(Hearth::NAME);

    assert_eq!(
        shop.baked(oak).map(|copy| copy.label),
        Some("oak"),
        "made and stored by the run"
    );
    assert!(shop.filed().is_empty(), "nothing on the GPU's channel");
    assert!(
        shop.wheel_channel().is_empty(),
        "nothing on the wheel's channel"
    );
}

/// **A copy is filed on its own device's channel.**
///
/// With a channel for each device, `Kiln` files on the GPU's and `Potter` on
/// the `Wheel`'s, each request naming its residency; neither run makes a copy.
#[test]
fn a_copy_is_filed_on_its_own_devices_channel() {
    let oak = AssetUUID::new_v5("clay/oak");
    let mut shop = Workshop::with_every_channel(&[oak]);
    shop.land(oak, "oak");
    let generation = shop.generation(oak);

    shop.run(Kiln::NAME);
    shop.run(Potter::NAME);

    assert_eq!(
        described(&shop.filed()),
        vec![(oak, Kiln::NAME, generation, Vec::new())],
        "the GPU's channel holds the kiln's request only"
    );
    assert_eq!(
        described(&shop.wheel_channel().drain()),
        vec![(oak, Potter::NAME, generation, Vec::new())],
        "the wheel's channel holds the potter's request only"
    );
    assert_eq!(shop.uploads_of("oak"), 0, "nothing made on the frame");
}

/// **A request makes the copy of the residency it was made for.**
///
/// Made by hand for `Kiln` and run on the GPU's reach, it reads the source at
/// its generation and uploads it, though no runner filed it; the copy is
/// staged under a lease that holds while the source stays at that generation.
#[test]
fn a_request_makes_the_copy_of_the_residency_it_was_made_for() {
    let oak = AssetUUID::new_v5("clay/oak");
    let shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");
    let request = CopyRequest::<Gpu>::of::<Kiln>(oak, shop.generation(oak), Vec::new());
    assert_eq!(
        (request.uuid, request.residency, request.generation),
        (oak, Kiln::NAME, shop.generation(oak)),
        "the request names the source, the residency and the generation"
    );

    let (_made, lease) = request.make(&shop.store, &shop.reach());

    assert_eq!(shop.uploads_of("oak"), 1, "the kiln's make ran");
    let Some(lease) = lease else {
        panic!("a copy made is staged under a lease");
    };
    assert!(
        lease.holds(),
        "the lease holds while the source is unchanged"
    );
    shop.land(oak, "oak v2");
    assert!(
        !lease.holds(),
        "the lease breaks once the source is replaced"
    );
}

/// **A request for a generation gone makes nothing.**
///
/// The source was replaced since the request was filed: the make reads no
/// source, uploads nothing and stages under no lease.
#[test]
fn a_request_for_a_generation_gone_makes_nothing() {
    let oak = AssetUUID::new_v5("clay/oak");
    let shop = Workshop::new(&[oak]);
    shop.land(oak, "oak v1");
    let request = CopyRequest::<Gpu>::of::<Kiln>(oak, shop.generation(oak), Vec::new());
    shop.land(oak, "oak v2");

    let (_made, lease) = request.make(&shop.store, &shop.reach());

    assert_eq!(
        shop.uploads_of("oak v1") + shop.uploads_of("oak v2"),
        0,
        "nothing made"
    );
    assert!(lease.is_none(), "nothing staged under a lease");
}

/// **A copy staged while the engine holds no asset store is retired.**
///
/// The copy is made off the frame and received, but the boundary finds no
/// store to land it in. It is retired all the same: nothing is left in flight
/// or parked for it, it is released at the next maintenance, and the next run
/// files its source again.
#[test]
fn a_copy_staged_without_a_store_is_retired() {
    let oak = AssetUUID::new_v5("clay/storeless");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");
    shop.run(Kiln::NAME);
    let before = Ticket::next();
    let staging = shop.make(shop.filed());
    let after = Ticket::next();
    assert_eq!(
        parked_between(&shop, before, after),
        1,
        "the premise: the copy made is parked in its pass"
    );
    shop.receive(staging);

    shop.runtime.resources.remove::<AssetStore>();
    shop.intake();
    shop.runtime.resources.insert(shop.store.clone());

    assert!(
        shop.ledger()
            .off_frame
            .in_flight
            .lock_recovered()
            .is_empty(),
        "the copy that could not land is no longer in flight"
    );
    assert_eq!(
        parked_between(&shop, before, after),
        0,
        "the copy that could not land is no longer parked"
    );
    assert_eq!(shop.copy(oak), None, "nothing is stored");
    assert_eq!(shop.ledger().retired_count(), 1, "it is retired");
    shop.maintenance();
    assert!(
        shop.released_made_of("oak"),
        "the copy that could not land is released at the next maintenance"
    );
    shop.run(Kiln::NAME);
    assert_eq!(
        uuids(&shop.filed()),
        vec![oak],
        "the source is filed again on the next run"
    );
}

/// **A copy dropped before it landed is retired.**
///
/// The copy is made off the frame, and dropped without reaching a reserve,
/// as a background job that finds none drops what it staged. It is retired:
/// nothing is left in flight or parked for it, it is released at the next
/// maintenance, and the next run files its source again.
#[test]
fn a_copy_dropped_unlanded_is_retired() {
    let oak = AssetUUID::new_v5("clay/dropped");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak");
    shop.run(Kiln::NAME);
    let mut filed = shop.filed();
    assert_eq!(uuids(&filed), vec![oak], "the premise: the source is filed");
    let before = Ticket::next();
    let (made, lease) = filed.remove(0).make(&shop.store, &shop.reach());
    let after = Ticket::next();
    assert_eq!(made.len(), 1, "the premise: one copy is made");
    assert_eq!(shop.uploads_of("oak"), 1, "the premise: made off the frame");

    drop(made);
    drop(lease);

    assert_eq!(
        shop.ledger().retired_count(),
        1,
        "the copy dropped is retired"
    );
    assert!(
        shop.ledger()
            .off_frame
            .in_flight
            .lock_recovered()
            .is_empty(),
        "the copy dropped is no longer in flight"
    );
    assert_eq!(
        parked_between(&shop, before, after),
        0,
        "the copy dropped is no longer parked"
    );
    shop.maintenance();
    assert!(
        shop.released_made_of("oak"),
        "the copy dropped is released at the next maintenance"
    );
    shop.run(Kiln::NAME);
    assert_eq!(
        uuids(&shop.filed()),
        vec![oak],
        "the source is filed again on the next run"
    );
}

/// **A remake dropped before it landed is made again.**
///
/// The clay's copy is held when its source is replaced: the run files the new
/// copy, made off the frame and dropped without reaching a reserve. The copy
/// held is made from the old source; the frames that follow make the new one.
#[test]
fn a_remake_dropped_unlanded_is_made_again() {
    let oak = AssetUUID::new_v5("clay/remake-dropped");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak v1");
    shop.run(Kiln::NAME);
    shop.fire_filed();
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak v1"),
        "the premise: the first copy landed"
    );

    shop.land(oak, "oak v2");
    shop.run(Kiln::NAME);
    let filed = shop.filed();
    assert_eq!(uuids(&filed), vec![oak], "the premise: the remake is filed");
    for request in filed {
        let (made, lease) = request.make(&shop.store, &shop.reach());
        drop(made);
        drop(lease);
    }
    shop.maintenance();

    for _ in 0..4 {
        shop.run(Kiln::NAME);
        shop.fire_filed();
        shop.maintenance();
    }
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak v2"),
        "the copy held stays made from the source replaced"
    );
}
