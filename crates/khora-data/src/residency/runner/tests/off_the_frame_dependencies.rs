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

//! Copies made off the frame on their dependencies' copies, both made off the frame.
//!
//! `Firing` copies the slips a glaze depends on, only those; `Glazing`
//! copies the glazes a `Rack` names, after the slips. Both upload their
//! source's label to a recording device, and run only in a runtime holding a
//! rack.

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
use khora_core::Runtime;
use khora_testkit::{FakeGpu, FakePipelines, GpuKind};

use super::{assert_uses_agree, system};
use crate::assets::AssetEviction;
use crate::assets::{AssetReferenceRegistration, AssetStore, AssetValueRegistration};
use crate::ecs::{AssetRef, Observer, SystemContext, World};
use crate::gpu::tests::free_unnamed_at_once;
use crate::gpu::SharedSamplers;
use crate::gpu::{Gpu, GpuReach};
use crate::residency::{take_in_copies, Copies, CopyRequest, MadeOffFrame, ResidencyLedger};

khora_core::register_asset_kind!(
    /// A test-only kind: a value only the glazes depending on it want a copy of.
    const SLIP = "residency_runner_slip"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a value a `Rack` names, which names slips.
    const GLAZE = "residency_runner_glaze"
);

/// A slip: its label, uploaded as its copy's bytes.
#[derive(Debug)]
struct Slip {
    label: &'static str,
}

impl Stored for Slip {}

impl Asset for Slip {
    const KIND: AssetKind = SLIP;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

/// A glaze: its label, and the slips it cannot be made without.
#[derive(Debug)]
struct Glaze {
    label: &'static str,
    slips: Vec<AssetUUID>,
}

impl Stored for Glaze {}

impl Asset for Glaze {
    const KIND: AssetKind = GLAZE;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.extend(self.slips.iter().map(|slip| NamedAsset::asset(*slip, SLIP)));
    }
}

inventory::submit!(AssetValueRegistration::of::<Slip>());
inventory::submit!(AssetValueRegistration::of::<Glaze>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Slip>(
    "residency_runner_off_the_frame_dependencies_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Glaze>(
    "residency_runner_off_the_frame_dependencies_tests",
    crate::residency::Wanted::Named
));

/// A copy on the device: the buffer holding the label it was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Coat {
    buffer: BufferId,
    label: &'static str,
}

/// The device copy of a slip.
#[derive(Debug)]
struct SlipCoat(Coat);

impl Stored for SlipCoat {}

/// The device copy of a glaze.
#[derive(Debug)]
struct GlazeCoat(Coat);

impl Stored for GlazeCoat {}

/// A resource naming glazes: what keeps them wanted.
#[derive(serde::Serialize)]
struct Rack(Vec<AssetRef<Glaze>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Rack>("ResidencyRunnerRack")
}

/// Returns the device of a runtime holding a rack: the studio's.
fn studio_device(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
    runtime.resources.get::<Rack>()?;
    runtime
        .backends
        .get::<Arc<dyn GraphicsDevice>>()
        .map(|device| &**device)
}

/// Uploads `label` to `device` for `residency`.
fn coat(
    residency: &'static str,
    label: &'static str,
    device: &dyn GraphicsDevice,
) -> Result<Coat, ResidencyError> {
    let buffer = device
        .create_buffer_with_data(
            &BufferDescriptor {
                label: Some(label.into()),
                size: label.len() as u64,
                usage: BufferUsage::VERTEX,
                mapped_at_creation: false,
            },
            label.as_bytes(),
        )
        .map_err(|error| ResidencyError::refused(residency, format!("{error:?}")))?;
    Ok(Coat { buffer, label })
}

/// Gives `coat`'s buffer back to `device`.
fn strip(residency: &'static str, coat: &Coat, device: &dyn GraphicsDevice) {
    if let Err(error) = device.destroy_buffer(coat.buffer) {
        log::warn!("{residency}: releasing a buffer failed: {error:?}");
    }
}

/// Slips copied off the frame, for the glazes that depend on them only.
struct Firing;

impl Residency for Firing {
    const NAME: &'static str = "residency_runner_firing";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Slip;
    type Resident = SlipCoat;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        studio_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        slip: &Slip,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<SlipCoat, ResidencyError> {
        coat(Self::NAME, slip.label, *device).map(SlipCoat)
    }

    fn release(copy: &SlipCoat, device: &mut &dyn GraphicsDevice) {
        strip(Self::NAME, &copy.0, *device);
    }
}

impl MadeOffFrame for Firing {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

crate::register_residency!(Firing, wanted = Dependency, off_frame = Gpu);

/// Glazes copied off the frame, on their slips' copies.
struct Glazing;

impl Residency for Glazing {
    const NAME: &'static str = "residency_runner_glazing";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Glaze;
    type Resident = GlazeCoat;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        studio_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        glaze: &Glaze,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<GlazeCoat, ResidencyError> {
        coat(Self::NAME, glaze.label, *device).map(GlazeCoat)
    }

    fn release(copy: &GlazeCoat, device: &mut &dyn GraphicsDevice) {
        strip(Self::NAME, &copy.0, *device);
    }
}

impl MadeOffFrame for Glazing {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

crate::register_residency!(
    Glazing,
    wanted = Named,
    after = [Firing::NAME],
    off_frame = Gpu
);

/// A world and a runtime holding the asset store, the reserve, the GPU's copy
/// channel, a rack and the whole GPU reach — a recording device, a pipeline
/// system and the shared samplers; the GPU's kind of work played by hand, on
/// that reach.
struct Studio {
    store: AssetStore,
    device: FakeGpu,
    pipelines: FakePipelines,
    samplers: SharedSamplers,
    reserve: Reserve,
    runtime: Runtime,
    world: World,
}

impl Studio {
    /// A studio whose rack names `named`.
    fn new(named: &[AssetUUID]) -> Self {
        let store = AssetStore::new();
        let device = FakeGpu::new();
        let reserve = Reserve::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(reserve.clone());
        runtime.resources.insert(CopyRequest::<Gpu>::channel());
        let samplers = SharedSamplers {
            linear_repeat: SamplerId(7),
        };
        runtime
            .resources
            .insert(Arc::new(FakePipelines::default()) as Arc<dyn PipelineSystem>);
        runtime.resources.insert(samplers);
        runtime
            .backends
            .insert(Arc::new(device.clone()) as Arc<dyn GraphicsDevice>);
        free_unnamed_at_once(&mut runtime);
        let mut studio = Self {
            store,
            device,
            pipelines: FakePipelines::default(),
            samplers,
            reserve,
            runtime,
            world: World::new(),
        };
        studio.rack(named);
        studio
    }

    /// Makes the rack name `named`, and nothing else.
    fn rack(&mut self, named: &[AssetUUID]) {
        self.runtime.resources.insert(Rack(
            named.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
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

    /// One frame of the residencies, in their order: slips, then glazes.
    fn frame(&mut self) {
        self.run(Firing::NAME);
        self.run(Glazing::NAME);
    }

    /// Lands a slip labelled `label` under `uuid`.
    fn land_slip(&self, uuid: AssetUUID, label: &'static str) {
        self.store
            .store::<Slip>()
            .write()
            .expect("the slip store")
            .insert(uuid, AssetHandle::new(Slip { label }));
    }

    /// Lands a glaze labelled `label`, naming `slips`, under `uuid`.
    fn land_glaze(&self, uuid: AssetUUID, label: &'static str, slips: &[AssetUUID]) {
        self.store
            .store::<Glaze>()
            .write()
            .expect("the glaze store")
            .insert(
                uuid,
                AssetHandle::new(Glaze {
                    label,
                    slips: slips.to_vec(),
                }),
            );
    }

    /// Takes every GPU copy request the runners filed, as the GPU's kind of work does.
    fn filed(&self) -> Vec<CopyRequest<Gpu>> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest<Gpu>>>()
            .expect("the studio holds the GPU's copy channel")
            .drain()
    }

    /// Makes each request off the frame by its own make, as the GPU's kind of work does, staged under its lease.
    fn make(&self, requests: Vec<CopyRequest<Gpu>>) -> Staging {
        let reach = GpuReach {
            device: &self.device,
            pipelines: &self.pipelines,
            samplers: &self.samplers,
        };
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

    /// Receives a run's staging, then lands what the reserve holds, as the next frame's start and boundary do.
    fn land(&self, staging: Staging) {
        self.reserve.receive(staging);
        take_in_copies(&self.runtime);
        self.assert_uses_agree();
    }

    /// Plays one whole trip of the filed requests: made off the frame, received, landed.
    fn fire_filed(&self) {
        self.land(self.make(self.filed()));
    }

    /// The end-of-frame maintenance.
    fn maintenance(&self) {
        AssetEviction::new().tick(&self.world, &self.runtime);
        self.assert_uses_agree();
    }

    /// Asserts that the uses count of the slips' and the glazes' ledgers equals its recount.
    fn assert_uses_agree(&self) {
        assert_uses_agree::<Firing>(&self.store);
        assert_uses_agree::<Glazing>(&self.store);
    }

    /// The copy the store holds for the slip `uuid`.
    fn slip_copy(&self, uuid: AssetUUID) -> Option<Coat> {
        self.store
            .store::<SlipCoat>()
            .read()
            .expect("the slip copies")
            .get(&uuid)
            .map(|copy| copy.0)
    }

    /// The copy the store holds for the glaze `uuid`.
    fn glaze_copy(&self, uuid: AssetUUID) -> Option<Coat> {
        self.store
            .store::<GlazeCoat>()
            .read()
            .expect("the glaze copies")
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

    /// Runs frames, each with its copies made and landed, until the glaze `uuid` has a copy; at most eight.
    fn settle(&mut self, uuid: AssetUUID) {
        for _ in 0..8 {
            if self.glaze_copy(uuid).is_some() {
                return;
            }
            self.frame();
            self.fire_filed();
        }
    }
}

/// Returns the uuid of each request of `filed`, in order.
fn uuids(filed: &[CopyRequest<Gpu>]) -> Vec<AssetUUID> {
    filed.iter().map(|request| request.uuid).collect()
}

/// Copies the slip `slip` as "slip v1" and the pot `pot` glazed on it, then
/// reglazes the pot as "pot v2" on the same slip; returns the slip's first
/// copy and the request the pot's runner files on it, taken out by the GPU's
/// kind of work and not made yet.
fn pot_filed_on_the_first_slip(
    studio: &mut Studio,
    slip: AssetUUID,
    pot: AssetUUID,
) -> (Coat, Vec<CopyRequest<Gpu>>) {
    studio.land_slip(slip, "slip v1");
    studio.land_glaze(pot, "pot", &[slip]);
    studio.settle(pot);
    let Some(first_slip) = studio.slip_copy(slip) else {
        panic!("the premise: the slip is copied for the glaze waiting on it");
    };
    studio.land_glaze(pot, "pot v2", &[slip]);
    studio.frame();
    let out = studio.filed();
    let slip_generation = studio
        .store
        .store::<SlipCoat>()
        .read()
        .expect("the slip copies")
        .generation(&slip);
    assert_eq!(
        out.iter()
            .map(|request| (request.uuid, request.with.clone()))
            .collect::<Vec<_>>(),
        vec![(pot, vec![(slip, slip_generation.expect("the slip's copy"))])],
        "the premise: the reglazed pot is filed by its runner on the slip's first copy"
    );
    (first_slip, out)
}

/// **A copy made off the frame on a dependency's copy replaced since is retired, and made again.**
///
/// The reglazed pot is filed by its runner on the slip's first copy; the slip
/// is fired again before the pot lands, and the slip's pass makes the pot
/// again on its new copy. The pot made on the first copy lands stale: it is
/// retired, never stored, and the store keeps the pot made on the new copy.
#[test]
fn a_copy_made_on_a_dependency_copy_replaced_since_is_retired_and_made_again() {
    let (slip, pot) = (
        AssetUUID::new_v5("glaze/slip"),
        AssetUUID::new_v5("glaze/pot"),
    );
    let mut studio = Studio::new(&[pot]);
    let (_, out) = pot_filed_on_the_first_slip(&mut studio, slip, pot);
    let staging = studio.make(out);
    let retired_before = studio
        .store
        .ledger::<ResidencyLedger<Glazing>>()
        .retired_count();

    // The slip is fired again before the pot lands.
    studio.land_slip(slip, "slip v2");
    studio.run(Firing::NAME);
    studio.fire_filed();
    assert_eq!(
        studio.slip_copy(slip).map(|copy| copy.label),
        Some("slip v2"),
        "the premise: the slip's new copy landed"
    );
    let Some(remade) = studio.glaze_copy(pot) else {
        panic!("the slip's pass makes the pot again, on the new copy");
    };
    assert_eq!(remade.label, "pot v2");

    studio.land(staging);
    assert_eq!(
        studio.glaze_copy(pot),
        Some(remade),
        "a copy made on a dependency's copy replaced since is never stored"
    );
    assert_eq!(
        studio
            .store
            .ledger::<ResidencyLedger<Glazing>>()
            .retired_count(),
        retired_before + 1,
        "it is retired, for the maintenance"
    );

    studio.frame();
    studio.fire_filed();
    assert_eq!(
        studio.glaze_copy(pot),
        Some(remade),
        "the pot made on the new copy is current: nothing is made again"
    );
    assert_eq!(studio.uploads_of("pot v2"), 2, "made twice: once retired");
}

/// **A dependency an in-flight copy is made on stays on the device until that copy lands.**
///
/// The pot's glaze is replaced by one naming the slip the jar uses, and is
/// filed on it; the jar goes off the rack before the new pot lands. The
/// maintenance between must not free the slip the pot is being made on: the
/// new pot lands at the next boundary, the old one standing until then, and
/// the slip is uploaded once.
#[test]
fn a_dependency_an_in_flight_copy_is_made_on_stays_until_it_lands() {
    let (red, blue) = (
        AssetUUID::new_v5("glaze/red"),
        AssetUUID::new_v5("glaze/blue"),
    );
    let (pot, jar) = (
        AssetUUID::new_v5("glaze/pot"),
        AssetUUID::new_v5("glaze/jar"),
    );
    let mut studio = Studio::new(&[pot, jar]);
    studio.land_slip(red, "red");
    studio.land_slip(blue, "blue");
    studio.land_glaze(pot, "pot on red", &[red]);
    studio.land_glaze(jar, "jar on blue", &[blue]);
    studio.settle(pot);
    studio.settle(jar);
    assert!(
        studio.glaze_copy(pot).is_some() && studio.glaze_copy(jar).is_some(),
        "the premise: both glazes are on the device"
    );

    // The pot is reglazed on blue and filed; the jar leaves the rack.
    studio.land_glaze(pot, "pot on blue", &[blue]);
    studio.frame();
    let filed = studio.filed();
    assert_eq!(
        uuids(&filed),
        vec![pot],
        "the premise: the new pot is filed"
    );
    let staging = studio.make(filed);
    studio.rack(&[pot]);
    studio.maintenance();
    assert_eq!(
        studio.glaze_copy(jar),
        None,
        "the premise: the jar is evicted"
    );

    studio.land(staging);
    assert_eq!(
        studio.glaze_copy(pot).map(|copy| copy.label),
        Some("pot on blue"),
        "the new pot lands: the slip it was made on was kept for it"
    );
    studio.frame();
    studio.fire_filed();
    assert_eq!(
        studio.glaze_copy(pot).map(|copy| copy.label),
        Some("pot on blue")
    );
    assert_eq!(studio.uploads_of("blue"), 1, "the slip is uploaded once");
}

/// **A dependent stays in the store while its remake is in flight.**
///
/// The slip's new copy is filed alone: the pot made on the old slip waits for
/// it, still bound. The slip's pass makes the pot again on the new slip; until
/// that pass lands, through the maintenances and a frame, the old pot stays in
/// the store and so does the old slip. They land together, and the next
/// maintenance releases the old pot and the old slip.
#[test]
fn a_dependent_stays_in_the_store_while_its_remake_is_in_flight() {
    let (slip, pot) = (
        AssetUUID::new_v5("glaze/slip"),
        AssetUUID::new_v5("glaze/pot"),
    );
    let mut studio = Studio::new(&[pot]);
    studio.land_slip(slip, "slip v1");
    studio.land_glaze(pot, "pot", &[slip]);
    studio.settle(pot);
    let (Some(old_slip), Some(old_pot)) = (studio.slip_copy(slip), studio.glaze_copy(pot)) else {
        panic!("the premise: the glaze and its slip are on the device");
    };

    studio.land_slip(slip, "slip v2");
    studio.frame();
    let filed = studio.filed();
    assert_eq!(
        uuids(&filed),
        vec![slip],
        "the premise: the slip alone is filed; the pot waits for it"
    );
    let staging = studio.make(filed);
    assert_eq!(
        studio.uploads_of("pot"),
        2,
        "the premise: the slip's pass makes the pot again, on the new slip"
    );

    studio.maintenance();
    studio.frame();
    assert_eq!(
        uuids(&studio.filed()),
        Vec::<AssetUUID>::new(),
        "nothing is filed again while the remake is in flight"
    );
    studio.maintenance();
    assert_eq!(
        studio.glaze_copy(pot),
        Some(old_pot),
        "the old pot stays while its remake is in flight"
    );
    assert_eq!(
        studio.slip_copy(slip),
        Some(old_slip),
        "the old slip stays while its new copy is in flight"
    );
    assert!(
        !studio
            .device
            .is_destroyed(GpuKind::Buffer, old_slip.buffer.0)
            && !studio
                .device
                .is_destroyed(GpuKind::Buffer, old_pot.buffer.0),
        "neither the old pot nor its old slip is released while the new pot is in flight"
    );

    studio.land(staging);
    assert_eq!(
        studio.slip_copy(slip).map(|copy| copy.label),
        Some("slip v2"),
        "the new slip lands"
    );
    let Some(new_pot) = studio.glaze_copy(pot) else {
        panic!("the new pot lands at the same boundary");
    };
    assert_ne!(new_pot.buffer, old_pot.buffer, "a new copy");
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, old_pot.buffer.0),
        "the old pot is released at the maintenance after the new one landed"
    );
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, old_slip.buffer.0),
        "and so is the old slip nothing is made with any more"
    );
    assert!(
        !studio
            .device
            .is_destroyed(GpuKind::Buffer, new_pot.buffer.0),
        "the new pot stays"
    );
}

/// **A superseded copy an in-flight copy is made with is kept.**
///
/// The reglazed pot is filed on the slip's first copy; the slip's second copy
/// lands before it, with the pot made again on it in the slip's pass, so no
/// copy in the store is made with the first slip any more. The maintenance
/// keeps the first slip for the pot in flight; once that pot lands, stale,
/// the next maintenance releases the first slip.
#[test]
fn a_superseded_copy_an_in_flight_copy_is_made_with_is_kept() {
    let (slip, pot) = (
        AssetUUID::new_v5("glaze/slip"),
        AssetUUID::new_v5("glaze/pot"),
    );
    let mut studio = Studio::new(&[pot]);
    let (first_slip, out) = pot_filed_on_the_first_slip(&mut studio, slip, pot);
    let Some(old_pot) = studio.glaze_copy(pot) else {
        panic!("the premise: the pot on the first slip is stored");
    };
    let staging = studio.make(out);

    studio.land_slip(slip, "slip v2");
    studio.run(Firing::NAME);
    studio.fire_filed();
    assert_eq!(
        studio.slip_copy(slip).map(|copy| copy.label),
        Some("slip v2"),
        "the premise: the slip's second copy landed"
    );
    let Some(remade) = studio.glaze_copy(pot) else {
        panic!("the premise: the pot is stored");
    };
    assert_ne!(
        remade.buffer, old_pot.buffer,
        "the premise: the pot in the store is made on the second slip"
    );
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, old_pot.buffer.0),
        "the premise: the pot made on the first slip is released"
    );
    assert!(
        !studio
            .device
            .is_destroyed(GpuKind::Buffer, first_slip.buffer.0),
        "the first slip is kept: the pot in flight is made with it"
    );

    studio.land(staging);
    assert_eq!(
        studio.glaze_copy(pot),
        Some(remade),
        "the premise: the pot made on the first slip is stale, never stored"
    );
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, first_slip.buffer.0),
        "the first slip is released once no copy in flight is made with it"
    );
}

/// **A superseded copy is kept while a request made with it is out, though its copy was filed again since.**
///
/// The reglazed pot is filed on the slip's first copy and taken by the GPU's
/// kind of work. It is reglazed again and filed again on the same slip, and
/// that copy lands; then the slip's second copy lands, with the pot made
/// again on it. The first request is still being made on the first slip, so
/// the maintenance keeps the first slip until it lands.
#[test]
fn a_superseded_copy_is_kept_while_a_request_made_with_it_is_out_though_filed_again() {
    let (slip, pot) = (
        AssetUUID::new_v5("glaze/slip"),
        AssetUUID::new_v5("glaze/pot"),
    );
    let mut studio = Studio::new(&[pot]);
    let (first_slip, out) = pot_filed_on_the_first_slip(&mut studio, slip, pot);

    studio.land_glaze(pot, "pot v3", &[slip]);
    studio.run(Glazing::NAME);
    let again = studio.filed();
    assert_eq!(
        uuids(&again),
        vec![pot],
        "the premise: the pot is filed again, on the slip's first copy"
    );
    studio.land(studio.make(again));
    let Some(filed_again) = studio.glaze_copy(pot) else {
        panic!("the premise: the pot filed again landed");
    };
    assert_eq!(filed_again.label, "pot v3");

    studio.land_slip(slip, "slip v2");
    studio.run(Firing::NAME);
    studio.fire_filed();
    assert_eq!(
        studio.slip_copy(slip).map(|copy| copy.label),
        Some("slip v2"),
        "the premise: the slip's second copy landed"
    );
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, filed_again.buffer.0),
        "the premise: the pot filed again on the first slip is released, made again on the second"
    );
    assert!(
        !studio
            .device
            .is_destroyed(GpuKind::Buffer, first_slip.buffer.0),
        "the first slip is kept: the request taken out on it has not landed"
    );

    studio.land(studio.make(out));
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, first_slip.buffer.0),
        "the first slip is released once that request has landed"
    );
}

/// **A superseded copy is kept while a request made with it is out, though its copy was taken off since.**
///
/// The reglazed pot is filed on the slip's first copy and taken by the GPU's
/// kind of work. The slip's second copy lands, then the glaze leaves the
/// store and its run takes it off: the request is still being made on the
/// first slip, so the maintenance keeps the first slip until it lands.
#[test]
fn a_superseded_copy_is_kept_while_a_request_made_with_it_is_out_though_taken_off() {
    let (slip, pot) = (
        AssetUUID::new_v5("glaze/slip"),
        AssetUUID::new_v5("glaze/pot"),
    );
    let mut studio = Studio::new(&[pot]);
    let (first_slip, out) = pot_filed_on_the_first_slip(&mut studio, slip, pot);
    let Some(old_pot) = studio.glaze_copy(pot) else {
        panic!("the premise: the pot on the first slip is stored");
    };

    studio.land_slip(slip, "slip v2");
    studio.run(Firing::NAME);
    studio.fire_filed();
    assert_eq!(
        studio.slip_copy(slip).map(|copy| copy.label),
        Some("slip v2"),
        "the premise: the slip's second copy landed"
    );
    studio
        .store
        .store::<Glaze>()
        .write()
        .expect("the glaze store")
        .remove(&pot);
    studio.run(Glazing::NAME);
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, old_pot.buffer.0),
        "the premise: the pot made on the first slip is released"
    );
    assert!(
        !studio
            .device
            .is_destroyed(GpuKind::Buffer, first_slip.buffer.0),
        "the first slip is kept: the request taken out on it has not landed"
    );

    studio.land(studio.make(out));
    studio.maintenance();
    assert!(
        studio
            .device
            .is_destroyed(GpuKind::Buffer, first_slip.buffer.0),
        "the first slip is released once that request has landed"
    );
}
