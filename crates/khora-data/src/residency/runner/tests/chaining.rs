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

//! Dependents chained in the pass that makes their dependency: made in the
//! same run of the device's kind of work, landed at the same boundary.
//!
//! `Milling` copies grain, `Sawing` the planks cut from it, both only for
//! what depends on them; `Joinery` copies the chairs a `Floor` names, each on
//! its plank's copy, on the GPU; `Turning` the stools it names, on the plank's
//! copy too, on a `Lathe`, a test-only device of another class. Each copy is a
//! buffer holding a label; a chair's or a stool's names the plank copy it was
//! made on, read through the copies its make reaches. `Spinning` copies the
//! spindles rails are made on, on the lathe; `Fitting` the rails a `Rack`
//! names, on a `Bench`, a test-only device of the lathe's class. They run only
//! in a runtime holding a floor.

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
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;
use khora_testkit::{FakeGpu, FakePipelines, GpuKind};

use super::{assert_uses_agree, system};
use crate::assets::AssetEviction;
use crate::assets::{AssetReferenceRegistration, AssetStore, AssetValueRegistration};
use crate::ecs::{AssetRef, Observer, SystemContext, World};
use crate::gpu::tests::free_unnamed_at_once;
use crate::gpu::{Gpu, GpuReach, SharedSamplers};
use crate::residency::{
    take_in_copies, Copies, CopyDevice, CopyRequest, MadeOffFrame, ResidencyLedger,
};

/// How many cycles a test plays, at most, for the copies to settle.
const MOST_CYCLES: usize = 16;

khora_core::register_asset_kind!(
    /// A test-only kind: grain, copied only for the planks cut from it.
    const GRAIN = "residency_runner_grain"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a plank, copied only for the chairs and stools made on it.
    const PLANK = "residency_runner_plank"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a chair a `Floor` names, made on a plank.
    const CHAIR = "residency_runner_chair"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a stool a `Floor` names, made on a plank.
    const STOOL = "residency_runner_stool"
);

/// Grain: its label, uploaded as its copy's bytes.
#[derive(Debug)]
struct Grain {
    label: &'static str,
}

impl Stored for Grain {}

impl Asset for Grain {
    const KIND: AssetKind = GRAIN;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

/// A plank: its label, the grain it is cut from, if any, and whether its make is refused.
#[derive(Debug)]
struct Plank {
    label: &'static str,
    grain: Option<AssetUUID>,
    refused: bool,
}

impl Stored for Plank {}

impl Asset for Plank {
    const KIND: AssetKind = PLANK;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.extend(self.grain.map(|grain| NamedAsset::asset(grain, GRAIN)));
    }
}

/// A chair: its label, and the plank it is made on.
#[derive(Debug)]
struct Chair {
    label: &'static str,
    plank: AssetUUID,
}

impl Stored for Chair {}

impl Asset for Chair {
    const KIND: AssetKind = CHAIR;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.push(NamedAsset::asset(self.plank, PLANK));
    }
}

/// A stool: its label, and the plank it is made on.
#[derive(Debug)]
struct Stool {
    label: &'static str,
    plank: AssetUUID,
}

impl Stored for Stool {}

impl Asset for Stool {
    const KIND: AssetKind = STOOL;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.push(NamedAsset::asset(self.plank, PLANK));
    }
}

inventory::submit!(AssetValueRegistration::of::<Grain>());
inventory::submit!(AssetValueRegistration::of::<Plank>());
inventory::submit!(AssetValueRegistration::of::<Chair>());
inventory::submit!(AssetValueRegistration::of::<Stool>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Grain>(
    "residency_runner_chaining_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Plank>(
    "residency_runner_chaining_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Chair>(
    "residency_runner_chaining_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Stool>(
    "residency_runner_chaining_tests",
    crate::residency::Wanted::Named
));

/// A copy on the device: the buffer holding its label.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    buffer: BufferId,
    label: String,
}

/// A copy whose label a test reads back.
trait Carved: Stored {
    /// The copy's piece.
    fn piece(&self) -> &Piece;
}

/// The device copy of grain.
#[derive(Debug)]
struct Milled(Piece);

impl Stored for Milled {}

impl Carved for Milled {
    fn piece(&self) -> &Piece {
        &self.0
    }
}

/// The device copy of a plank.
#[derive(Debug)]
struct Sawn(Piece);

impl Stored for Sawn {}

impl Carved for Sawn {
    fn piece(&self) -> &Piece {
        &self.0
    }
}

/// The device copy of a chair.
#[derive(Debug)]
struct Joined(Piece);

impl Stored for Joined {}

impl Carved for Joined {
    fn piece(&self) -> &Piece {
        &self.0
    }
}

/// The device copy of a stool.
#[derive(Debug)]
struct Turned(Piece);

impl Stored for Turned {}

impl Carved for Turned {
    fn piece(&self) -> &Piece {
        &self.0
    }
}

/// A resource naming chairs and stools: what keeps them wanted.
#[derive(serde::Serialize)]
struct Floor {
    chairs: Vec<AssetRef<Chair>>,
    stools: Vec<AssetRef<Stool>>,
}

inventory::submit! {
    AssetReferenceRegistration::resource::<Floor>("ResidencyRunnerFloor")
}

/// A test-only device of a class other than the GPU's: what its kind of work reaches is a graphics device.
struct Lathe;

impl CopyDevice for Lathe {
    type Reach<'a> = &'a dyn GraphicsDevice;
    const CLASS: DeviceClass = DeviceClass::Other;
}

/// What a chair or a stool is made on: the device, and the copies of the planks it reads.
struct Joint<'a> {
    device: &'a dyn GraphicsDevice,
    copies: Copies<'a>,
}

/// Returns the device of a runtime holding a floor: the carpentry's.
fn carpentry_device(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
    runtime.resources.get::<Floor>()?;
    runtime
        .backends
        .get::<Arc<dyn GraphicsDevice>>()
        .map(|device| &**device)
}

/// Returns what a chair or a stool is made on in a runtime holding a floor, reading the store's copies.
fn joint(runtime: &Runtime) -> Option<Joint<'_>> {
    Some(Joint {
        device: carpentry_device(runtime)?,
        copies: Copies::of(runtime.resources.get::<AssetStore>()?),
    })
}

/// Uploads `label` to `device` for `residency`.
fn upload(
    residency: &'static str,
    label: String,
    device: &dyn GraphicsDevice,
) -> Result<Piece, ResidencyError> {
    let buffer = device
        .create_buffer_with_data(
            &BufferDescriptor {
                label: Some(label.clone().into()),
                size: label.len() as u64,
                usage: BufferUsage::VERTEX,
                mapped_at_creation: false,
            },
            label.as_bytes(),
        )
        .map_err(|error| ResidencyError::refused(residency, format!("{error:?}")))?;
    Ok(Piece { buffer, label })
}

/// Uploads `label` made on the plank `plank`, naming the plank copy `joint` reads: "nothing" without one.
fn assemble(
    residency: &'static str,
    label: &str,
    plank: AssetUUID,
    joint: &Joint<'_>,
) -> Result<Piece, ResidencyError> {
    let on = joint
        .copies
        .get::<Sawn>(plank)
        .map_or_else(|| "nothing".to_owned(), |sawn| sawn.0.label.clone());
    upload(residency, format!("{label} on {on}"), joint.device)
}

/// Gives `piece`'s buffer back to `device`.
fn burn(residency: &'static str, piece: &Piece, device: &dyn GraphicsDevice) {
    if let Err(error) = device.destroy_buffer(piece.buffer) {
        log::warn!("{residency}: releasing a buffer failed: {error:?}");
    }
}

/// Grain copied off the frame, for the planks cut from it only.
struct Milling;

impl Residency for Milling {
    const NAME: &'static str = "residency_runner_milling";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Grain;
    type Resident = Milled;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        carpentry_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        grain: &Grain,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<Milled, ResidencyError> {
        upload(Self::NAME, grain.label.to_owned(), *device).map(Milled)
    }

    fn release(copy: &Milled, device: &mut &dyn GraphicsDevice) {
        burn(Self::NAME, &copy.0, *device);
    }
}

impl MadeOffFrame for Milling {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

crate::register_residency!(Milling, wanted = Dependency, off_frame = Gpu);

/// Planks copied off the frame, on their grain's copy, for the chairs and stools made on them only.
struct Sawing;

impl Residency for Sawing {
    const NAME: &'static str = "residency_runner_sawing";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Plank;
    type Resident = Sawn;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        carpentry_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        plank: &Plank,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<Sawn, ResidencyError> {
        if plank.refused {
            return Err(ResidencyError::refused(
                Self::NAME,
                format!("`{}` is knotted", plank.label),
            ));
        }
        upload(Self::NAME, plank.label.to_owned(), *device).map(Sawn)
    }

    fn release(copy: &Sawn, device: &mut &dyn GraphicsDevice) {
        burn(Self::NAME, &copy.0, *device);
    }
}

impl MadeOffFrame for Sawing {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

crate::register_residency!(
    Sawing,
    wanted = Dependency,
    after = [Milling::NAME],
    off_frame = Gpu
);

/// Chairs copied off the frame on the GPU, each on its plank's copy.
struct Joinery;

impl Residency for Joinery {
    const NAME: &'static str = "residency_runner_joinery";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Chair;
    type Resident = Joined;
    type Form = ();
    type Target<'a> = Joint<'a>;

    fn target(runtime: &Runtime) -> Option<Joint<'_>> {
        joint(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        chair: &Chair,
        _form: (),
        joint: &mut Joint<'_>,
    ) -> Result<Joined, ResidencyError> {
        assemble(Self::NAME, chair.label, chair.plank, joint).map(Joined)
    }

    fn release(copy: &Joined, joint: &mut Joint<'_>) {
        burn(Self::NAME, &copy.0, joint.device);
    }
}

impl MadeOffFrame for Joinery {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, copies: Copies<'a>) -> Joint<'a> {
        Joint {
            device: reach.device,
            copies,
        }
    }
}

crate::register_residency!(
    Joinery,
    wanted = Named,
    after = [Sawing::NAME],
    off_frame = Gpu
);

/// Stools copied off the frame on the lathe, each on its plank's copy.
struct Turning;

impl Residency for Turning {
    const NAME: &'static str = "residency_runner_turning";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Stool;
    type Resident = Turned;
    type Form = ();
    type Target<'a> = Joint<'a>;

    fn target(runtime: &Runtime) -> Option<Joint<'_>> {
        joint(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        stool: &Stool,
        _form: (),
        joint: &mut Joint<'_>,
    ) -> Result<Turned, ResidencyError> {
        assemble(Self::NAME, stool.label, stool.plank, joint).map(Turned)
    }

    fn release(copy: &Turned, joint: &mut Joint<'_>) {
        burn(Self::NAME, &copy.0, joint.device);
    }
}

impl MadeOffFrame for Turning {
    type Device = Lathe;

    fn copy_target<'a>(reach: &&'a dyn GraphicsDevice, copies: Copies<'a>) -> Joint<'a> {
        Joint {
            device: *reach,
            copies,
        }
    }
}

crate::register_residency!(
    Turning,
    wanted = Named,
    after = [Sawing::NAME],
    off_frame = Lathe
);

khora_core::register_asset_kind!(
    /// A test-only kind: a spindle, turned only for the rails made on it.
    const SPINDLE = "residency_runner_spindle"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a rail a `Rack` names, made on a spindle.
    const RAIL = "residency_runner_rail"
);

/// A spindle: its label, uploaded as its copy's bytes.
#[derive(Debug)]
struct Spindle {
    label: &'static str,
}

impl Stored for Spindle {}

impl Asset for Spindle {
    const KIND: AssetKind = SPINDLE;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

/// A rail: its label, and the spindle it is made on.
#[derive(Debug)]
struct Rail {
    label: &'static str,
    spindle: AssetUUID,
}

impl Stored for Rail {}

impl Asset for Rail {
    const KIND: AssetKind = RAIL;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.push(NamedAsset::asset(self.spindle, SPINDLE));
    }
}

inventory::submit!(AssetValueRegistration::of::<Spindle>());
inventory::submit!(AssetValueRegistration::of::<Rail>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Spindle>(
    "residency_runner_chaining_tests",
    crate::residency::Wanted::Named
));
inventory::submit!(crate::assets::CpuReaderRegistration::of::<Rail>(
    "residency_runner_chaining_tests",
    crate::residency::Wanted::Named
));

/// The device copy of a spindle.
#[derive(Debug)]
struct Spun(Piece);

impl Stored for Spun {}

/// The device copy of a rail.
#[derive(Debug)]
struct Fitted(Piece);

impl Stored for Fitted {}

impl Carved for Fitted {
    fn piece(&self) -> &Piece {
        &self.0
    }
}

/// A resource naming rails: what keeps them wanted.
#[derive(serde::Serialize)]
struct Rack {
    rails: Vec<AssetRef<Rail>>,
}

inventory::submit! {
    AssetReferenceRegistration::resource::<Rack>("ResidencyRunnerRack")
}

/// A test-only device of the lathe's class, another device: what its kind of work reaches is a graphics device.
struct Bench;

impl CopyDevice for Bench {
    type Reach<'a> = &'a dyn GraphicsDevice;
    const CLASS: DeviceClass = DeviceClass::Other;
}

/// Spindles copied off the frame on the lathe, for the rails made on them only.
struct Spinning;

impl Residency for Spinning {
    const NAME: &'static str = "residency_runner_spinning";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Spindle;
    type Resident = Spun;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        carpentry_device(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        spindle: &Spindle,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<Spun, ResidencyError> {
        upload(Self::NAME, spindle.label.to_owned(), *device).map(Spun)
    }

    fn release(copy: &Spun, device: &mut &dyn GraphicsDevice) {
        burn(Self::NAME, &copy.0, *device);
    }
}

impl MadeOffFrame for Spinning {
    type Device = Lathe;

    fn copy_target<'a>(
        reach: &&'a dyn GraphicsDevice,
        _copies: Copies<'a>,
    ) -> &'a dyn GraphicsDevice {
        *reach
    }
}

crate::register_residency!(Spinning, wanted = Dependency, off_frame = Lathe);

/// Rails copied off the frame on the bench, each on its spindle's copy.
struct Fitting;

impl Residency for Fitting {
    const NAME: &'static str = "residency_runner_fitting";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = Rail;
    type Resident = Fitted;
    type Form = ();
    type Target<'a> = Joint<'a>;

    fn target(runtime: &Runtime) -> Option<Joint<'_>> {
        joint(runtime)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        rail: &Rail,
        _form: (),
        joint: &mut Joint<'_>,
    ) -> Result<Fitted, ResidencyError> {
        let on = joint
            .copies
            .get::<Spun>(rail.spindle)
            .map_or_else(|| "nothing".to_owned(), |spun| spun.0.label.clone());
        upload(Self::NAME, format!("{} on {on}", rail.label), joint.device).map(Fitted)
    }

    fn release(copy: &Fitted, joint: &mut Joint<'_>) {
        burn(Self::NAME, &copy.0, joint.device);
    }
}

impl MadeOffFrame for Fitting {
    type Device = Bench;

    fn copy_target<'a>(reach: &&'a dyn GraphicsDevice, copies: Copies<'a>) -> Joint<'a> {
        Joint {
            device: *reach,
            copies,
        }
    }
}

crate::register_residency!(
    Fitting,
    wanted = Named,
    after = [Spinning::NAME],
    off_frame = Bench
);

/// A world and a runtime holding the asset store, the reserve, the copy
/// channels of the GPU and of the lathe, a floor and the whole GPU reach — a
/// recording device, a pipeline system and the shared samplers; each device's
/// kind of work played by hand, a pass per request.
struct Carpentry {
    store: AssetStore,
    device: FakeGpu,
    pipelines: FakePipelines,
    samplers: SharedSamplers,
    reserve: Reserve,
    runtime: Runtime,
    world: World,
}

impl Carpentry {
    /// A carpentry whose floor names `chairs` and `stools`.
    fn new(chairs: &[AssetUUID], stools: &[AssetUUID]) -> Self {
        let store = AssetStore::new();
        let device = FakeGpu::new();
        let reserve = Reserve::new();
        let samplers = SharedSamplers {
            linear_repeat: SamplerId(7),
        };
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(reserve.clone());
        runtime.resources.insert(CopyRequest::<Gpu>::channel());
        runtime.resources.insert(CopyRequest::<Lathe>::channel());
        runtime
            .resources
            .insert(Arc::new(FakePipelines::default()) as Arc<dyn PipelineSystem>);
        runtime.resources.insert(samplers);
        runtime.resources.insert(Floor {
            chairs: chairs.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
            stools: stools.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        });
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

    /// One frame of the residencies, in their order: grain, planks, then chairs and stools.
    fn frame(&mut self) {
        for name in [Milling::NAME, Sawing::NAME, Joinery::NAME, Turning::NAME] {
            self.run(name);
        }
    }

    /// Lands grain labelled `label` under `uuid`.
    fn land_grain(&self, uuid: AssetUUID, label: &'static str) {
        self.store
            .store::<Grain>()
            .write_recovered()
            .insert(uuid, AssetHandle::new(Grain { label }));
    }

    /// Lands a plank labelled `label`, cut from `grain`, under `uuid`.
    fn land_plank(&self, uuid: AssetUUID, label: &'static str, grain: Option<AssetUUID>) {
        self.store.store::<Plank>().write_recovered().insert(
            uuid,
            AssetHandle::new(Plank {
                label,
                grain,
                refused: false,
            }),
        );
    }

    /// Lands a plank labelled `label` under `uuid`, whose make is refused.
    fn land_knotted_plank(&self, uuid: AssetUUID, label: &'static str) {
        self.store.store::<Plank>().write_recovered().insert(
            uuid,
            AssetHandle::new(Plank {
                label,
                grain: None,
                refused: true,
            }),
        );
    }

    /// Lands a chair labelled `label`, made on `plank`, under `uuid`.
    fn land_chair(&self, uuid: AssetUUID, label: &'static str, plank: AssetUUID) {
        self.store
            .store::<Chair>()
            .write_recovered()
            .insert(uuid, AssetHandle::new(Chair { label, plank }));
    }

    /// Lands a stool labelled `label`, made on `plank`, under `uuid`.
    fn land_stool(&self, uuid: AssetUUID, label: &'static str, plank: AssetUUID) {
        self.store
            .store::<Stool>()
            .write_recovered()
            .insert(uuid, AssetHandle::new(Stool { label, plank }));
    }

    /// Takes every GPU copy request the runners filed, as the GPU's kind of work does.
    fn filed(&self) -> Vec<CopyRequest<Gpu>> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest<Gpu>>>()
            .expect("the carpentry holds the GPU's copy channel")
            .drain()
    }

    /// Takes every lathe copy request the runners filed, as the lathe's kind of work does.
    fn lathe_filed(&self) -> Vec<CopyRequest<Lathe>> {
        self.runtime
            .resources
            .get::<Channel<CopyRequest<Lathe>>>()
            .expect("the carpentry holds the lathe's copy channel")
            .drain()
    }

    /// Makes each GPU request's pass, as the GPU's kind of work does, each staged under its request's lease.
    fn pass(&self, requests: Vec<CopyRequest<Gpu>>) -> Staging {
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

    /// Makes each lathe request's pass, as the lathe's kind of work does, each staged under its request's lease.
    fn lathe_pass(&self, requests: Vec<CopyRequest<Lathe>>) -> Staging {
        let reach: &dyn GraphicsDevice = &self.device;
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

    /// Receives a pass's staging, then lands what the reserve holds, as the next frame's start and boundary do.
    fn land(&self, staging: Staging) {
        self.reserve.receive(staging);
        take_in_copies(&self.runtime);
        self.assert_uses_agree();
    }

    /// Asserts that the uses count of every ledger of the carpentry equals its recount.
    fn assert_uses_agree(&self) {
        assert_uses_agree::<Milling>(&self.store);
        assert_uses_agree::<Sawing>(&self.store);
        assert_uses_agree::<Joinery>(&self.store);
        assert_uses_agree::<Turning>(&self.store);
        assert_uses_agree::<Spinning>(&self.store);
        assert_uses_agree::<Fitting>(&self.store);
    }

    /// Plays one frame, then makes and lands what it filed on both devices; returns how many requests it filed.
    fn cycle(&mut self) -> usize {
        self.frame();
        let (gpu, lathe) = (self.filed(), self.lathe_filed());
        let filed = gpu.len() + lathe.len();
        self.land(self.pass(gpu));
        self.land(self.lathe_pass(lathe));
        filed
    }

    /// Plays cycles until two in a row file nothing.
    fn settle(&mut self) {
        let mut quiet = 0;
        for _ in 0..MOST_CYCLES {
            quiet = if self.cycle() == 0 { quiet + 1 } else { 0 };
            if quiet == 2 {
                return;
            }
        }
        panic!("the copies still move after {MOST_CYCLES} cycles");
    }

    /// The label of the copy of `T` the store holds for `uuid`.
    fn copy<T: Carved>(&self, uuid: AssetUUID) -> Option<String> {
        self.store
            .store::<T>()
            .read_recovered()
            .get(&uuid)
            .map(|copy| copy.piece().label.clone())
    }

    /// How many buffers were uploaded holding `label`.
    fn uploads_of(&self, label: &str) -> usize {
        let writes = self.device.writes();
        (writes.iter())
            .filter(|write| write.data == label.as_bytes())
            .count()
    }

    /// Every label uploaded that starts with `prefix`.
    fn uploads_starting_with(&self, prefix: &str) -> Vec<String> {
        let writes = self.device.writes();
        (writes.iter())
            .filter(|write| write.data.starts_with(prefix.as_bytes()))
            .map(|write| String::from_utf8_lossy(&write.data).into_owned())
            .collect()
    }

    /// How many copies of `R` wait for the next maintenance to be released.
    fn retired<R: Residency>(&self) -> usize {
        self.store.ledger::<ResidencyLedger<R>>().retired_count()
    }
}

/// Returns the uuid of each request of `filed`, in order.
fn uuids<D: CopyDevice>(filed: &[CopyRequest<D>]) -> Vec<AssetUUID> {
    filed.iter().map(|request| request.uuid).collect()
}

/// Plays the end-of-frame maintenance in `shop`.
fn maintenance(shop: &Carpentry) {
    AssetEviction::new().tick(&shop.world, &shop.runtime);
    shop.assert_uses_agree();
}

/// Returns whether a buffer uploaded holding `label` was given back to `shop`'s device.
fn released_made_of(shop: &Carpentry, label: &str) -> bool {
    let released = shop.device.destroyed_of(GpuKind::Buffer);
    (released.into_iter()).any(|buffer| shop.device.contents(BufferId(buffer)) == label.as_bytes())
}

/// Runs the spindles' and the rails' residencies once, then makes and lands
/// what they filed, on the lathe and on the bench; returns how many requests
/// they filed.
fn rack_cycle(shop: &mut Carpentry) -> usize {
    shop.run(Spinning::NAME);
    shop.run(Fitting::NAME);
    let lathe = shop.lathe_filed();
    let bench = shop
        .runtime
        .resources
        .get::<Channel<CopyRequest<Bench>>>()
        .expect("the rack's runtime holds the bench's copy channel")
        .drain();
    let filed = lathe.len() + bench.len();
    shop.land(shop.lathe_pass(lathe));
    let reach: &dyn GraphicsDevice = &shop.device;
    let mut staging = Staging::new();
    for request in bench {
        let (made, lease) = request.make(&shop.store, &reach);
        match lease {
            Some(lease) => staging.stage_while(made, lease),
            None => staging.stage(made),
        }
    }
    shop.land(staging);
    filed
}

/// Plays [`MOST_CYCLES`] cycles: enough for a copy waiting on a chain of asks to be made.
fn play(shop: &mut Carpentry) {
    for _ in 0..MOST_CYCLES {
        shop.cycle();
    }
}

/// **A chained dependent whose dependency did not land is retired, and asked again.**
///
/// The grain's pass chains the plank waiting on it, then the chair waiting
/// on the plank, made on the plank made in the pass. The plank's source is
/// replaced before the boundary: the plank made in the pass does not land, so
/// the chair made on it is retired too, and made again on the new plank.
#[test]
fn a_chained_dependent_whose_dependency_did_not_land_is_retired_and_asked_again() {
    let (ash, oak, seat) = (
        AssetUUID::new_v5("carpentry/ash"),
        AssetUUID::new_v5("carpentry/oak"),
        AssetUUID::new_v5("carpentry/seat"),
    );
    let mut shop = Carpentry::new(&[seat], &[]);
    shop.land_plank(oak, "oak v1", Some(ash));
    shop.land_chair(seat, "seat", oak);
    shop.settle();
    assert!(
        shop.copy::<Joined>(seat).is_none(),
        "the premise: the chair waits for its plank, which waits for its grain"
    );

    shop.land_grain(ash, "ash");
    shop.frame();
    let filed = shop.filed();
    assert_eq!(
        uuids(&filed),
        vec![ash],
        "the premise: the grain alone is filed"
    );
    let staging = shop.pass(filed);
    assert_eq!(
        shop.uploads_of("seat on oak v1"),
        1,
        "the grain's pass chains the plank, then the chair on the plank made in it"
    );

    shop.land_plank(oak, "oak v2", Some(ash));
    shop.land(staging);

    assert_eq!(
        shop.copy::<Milled>(ash).as_deref(),
        Some("ash"),
        "the grain lands: its pass's lease holds"
    );
    assert_eq!(
        shop.copy::<Sawn>(oak),
        None,
        "the plank made from a source replaced since does not land"
    );
    assert_eq!(
        shop.copy::<Joined>(seat),
        None,
        "the chair made on a plank that did not land does not land"
    );
    assert_eq!(shop.retired::<Joinery>(), 1, "the chair is retired");

    shop.settle();
    assert_eq!(
        shop.copy::<Joined>(seat).as_deref(),
        Some("seat on oak v2"),
        "the chair is asked again, and made on the new plank"
    );
}

/// **A dependent on another device class is not chained.**
///
/// A chair and a stool wait on one plank. The plank's pass, on the GPU,
/// chains the chair; the stool, made on the lathe, waits for its runner,
/// which files it on the lathe's channel once the plank has landed.
#[test]
fn a_chained_dependent_on_another_device_class_is_not_chained() {
    let (oak, seat, stool) = (
        AssetUUID::new_v5("carpentry/oak"),
        AssetUUID::new_v5("carpentry/seat"),
        AssetUUID::new_v5("carpentry/stool"),
    );
    let mut shop = Carpentry::new(&[seat], &[stool]);
    shop.land_plank(oak, "oak", None);
    shop.land_chair(seat, "seat", oak);
    shop.land_stool(stool, "stool", oak);
    shop.frame();
    shop.frame();
    let filed = shop.filed();
    assert_eq!(
        uuids(&filed),
        vec![oak],
        "the premise: the plank alone is filed"
    );
    assert!(
        shop.lathe_filed().is_empty(),
        "the premise: the stool waits for its plank"
    );

    let staging = shop.pass(filed);
    assert_eq!(
        shop.uploads_of("seat on oak"),
        1,
        "the plank's pass chains the chair made on the GPU"
    );
    assert_eq!(
        shop.uploads_starting_with("stool"),
        Vec::<String>::new(),
        "the plank's pass makes nothing on the lathe"
    );
    shop.land(staging);
    assert_eq!(
        shop.copy::<Joined>(seat).as_deref(),
        Some("seat on oak"),
        "the chair lands at the plank's boundary"
    );
    assert_eq!(
        shop.copy::<Turned>(stool),
        None,
        "the stool is not made yet"
    );

    shop.frame();
    assert_eq!(
        uuids(&shop.lathe_filed()),
        vec![stool],
        "the stool is filed by its runner, on the lathe, once the plank has landed"
    );
}

/// **A refused dependency chains nothing.**
///
/// Two planks are filed, each waited on by a chair; the knotted one is
/// refused. The sound plank's pass chains its chair; the refused one's pass
/// makes no chair, and that chair stays without a copy.
#[test]
fn a_refused_dependency_chains_nothing() {
    let (oak, knot, sound, wobbly) = (
        AssetUUID::new_v5("carpentry/oak"),
        AssetUUID::new_v5("carpentry/knot"),
        AssetUUID::new_v5("carpentry/sound"),
        AssetUUID::new_v5("carpentry/wobbly"),
    );
    let mut shop = Carpentry::new(&[sound, wobbly], &[]);
    shop.land_plank(oak, "oak", None);
    shop.land_knotted_plank(knot, "knot");
    shop.land_chair(sound, "sound", oak);
    shop.land_chair(wobbly, "wobbly", knot);
    shop.frame();
    shop.frame();
    let filed = shop.filed();
    let mut planks = uuids(&filed);
    planks.sort();
    let mut expected = vec![oak, knot];
    expected.sort();
    assert_eq!(planks, expected, "the premise: both planks are filed");

    let staging = shop.pass(filed);
    assert_eq!(
        shop.uploads_of("sound on oak"),
        1,
        "the sound plank's pass chains its chair"
    );
    assert_eq!(
        shop.uploads_starting_with("wobbly"),
        Vec::<String>::new(),
        "the refused plank's pass makes no chair"
    );
    shop.land(staging);
    assert!(
        shop.copy::<Joined>(sound).is_some(),
        "the chained chair lands"
    );
    assert_eq!(
        shop.copy::<Joined>(wobbly),
        None,
        "the chair on the refused plank has no copy"
    );
    assert_eq!(
        shop.retired::<Joinery>(),
        0,
        "no chair was made for the refused plank, so none is retired"
    );
}

/// **A dependent changed while its dependency's remake is refused is made again on the copy held.**
///
/// The chair is made on its plank. The plank is replaced by a knotted one,
/// whose make the device refuses each time it is filed, so the plank's old
/// copy stays in the store. The chair is changed too: it is made again on the
/// plank copy the store holds, not left waiting for a plank copy that never
/// comes.
#[test]
fn a_dependent_changed_while_its_dependencys_remake_is_refused_is_made_on_the_copy_held() {
    let (oak, seat) = (
        AssetUUID::new_v5("carpentry/oak"),
        AssetUUID::new_v5("carpentry/seat"),
    );
    let mut shop = Carpentry::new(&[seat], &[]);
    shop.land_plank(oak, "oak", None);
    shop.land_chair(seat, "seat", oak);
    shop.settle();
    assert_eq!(
        shop.copy::<Joined>(seat).as_deref(),
        Some("seat on oak"),
        "the premise: the chair is made on its plank"
    );

    shop.land_knotted_plank(oak, "knotted oak");
    shop.land_chair(seat, "seat v2", oak);
    for _ in 0..4 {
        shop.cycle();
    }

    assert_eq!(
        shop.copy::<Sawn>(oak).as_deref(),
        Some("oak"),
        "the premise: the knotted plank is refused, the old plank copy stays"
    );
    assert_eq!(
        shop.copy::<Joined>(seat).as_deref(),
        Some("seat v2 on oak"),
        "the changed chair is made again on the plank copy held"
    );
}

/// **A dependent made on another device of its dependency's class is made once, on its dependency.**
///
/// The spindle is made on the lathe; the rail made on it, on the bench, a
/// device of the same class. The spindle's pass cannot make the rail, so its
/// runner files it once the spindle has landed: it is made once, on that
/// spindle, and no make of it reads a copy its pass did not make.
#[test]
fn a_dependent_on_another_device_of_its_dependencys_class_is_made_once_on_its_dependency() {
    let (birch, rail) = (
        AssetUUID::new_v5("carpentry/birch"),
        AssetUUID::new_v5("carpentry/rail"),
    );
    let mut shop = Carpentry::new(&[], &[]);
    shop.runtime
        .resources
        .insert(CopyRequest::<Bench>::channel());
    shop.runtime.resources.insert(Rack {
        rails: vec![AssetRef::Asset(rail)],
    });
    shop.store
        .store::<Spindle>()
        .write_recovered()
        .insert(birch, AssetHandle::new(Spindle { label: "birch" }));
    shop.store.store::<Rail>().write_recovered().insert(
        rail,
        AssetHandle::new(Rail {
            label: "rail",
            spindle: birch,
        }),
    );

    let mut quiet = 0;
    for _ in 0..MOST_CYCLES {
        quiet = if rack_cycle(&mut shop) == 0 {
            quiet + 1
        } else {
            0
        };
        if quiet == 2 {
            break;
        }
    }

    assert_eq!(
        shop.copy::<Fitted>(rail).as_deref(),
        Some("rail on birch"),
        "the rail is made on its spindle"
    );
    assert_eq!(
        shop.uploads_starting_with("rail"),
        vec!["rail on birch".to_owned()],
        "the rail is made once, never on a spindle copy its pass did not make"
    );
    assert_eq!(
        shop.retired::<Fitting>(),
        0,
        "no make of the rail was retired"
    );
}

/// **A superseded copy goes in the maintenance its last use goes.**
///
/// Three stools are made on one plank. The plank is made again: its old copy
/// is superseded, kept while a stool held was made on it. The stools are made
/// again on the new plank one at a time, a maintenance after each: the old
/// plank copy is released in the maintenance after the third, not before.
#[test]
fn a_superseded_copy_goes_when_its_last_use_goes() {
    let oak = AssetUUID::new_v5("carpentry/oak");
    let stools = [
        "carpentry/stool/one",
        "carpentry/stool/two",
        "carpentry/stool/three",
    ]
    .map(AssetUUID::new_v5);
    let mut shop = Carpentry::new(&[], &stools);
    shop.land_plank(oak, "oak v1", None);
    for (stool, label) in stools.iter().zip(["one", "two", "three"]) {
        shop.land_stool(*stool, label, oak);
    }
    shop.settle();
    for (stool, label) in stools.iter().zip(["one", "two", "three"]) {
        assert_eq!(
            shop.copy::<Turned>(*stool),
            Some(format!("{label} on oak v1")),
            "the premise: each stool is made on the plank"
        );
    }

    shop.land_plank(oak, "oak v2", None);
    shop.frame();
    let planks = shop.filed();
    assert_eq!(uuids(&planks), vec![oak], "the premise: the plank is filed");
    shop.land(shop.pass(planks));
    assert_eq!(
        shop.copy::<Sawn>(oak).as_deref(),
        Some("oak v2"),
        "the premise: the plank is made again"
    );
    shop.frame();
    let remakes = shop.lathe_filed();
    assert_eq!(
        remakes.len(),
        3,
        "the premise: the three stools are filed on the new plank"
    );
    maintenance(&shop);
    assert!(
        !released_made_of(&shop, "oak v1"),
        "the old plank copy is kept while three stools held are made on it"
    );

    for (index, remake) in remakes.into_iter().enumerate() {
        shop.land(shop.lathe_pass(vec![remake]));
        maintenance(&shop);
        let last = index == 2;
        assert_eq!(
            released_made_of(&shop, "oak v1"),
            last,
            "after {} stools made again, the old plank copy is released: {last} expected",
            index + 1
        );
    }
    assert!(
        !released_made_of(&shop, "oak v2"),
        "the plank copy the stools are made on stays"
    );
    for (stool, label) in stools.iter().zip(["one", "two", "three"]) {
        assert_eq!(
            shop.copy::<Turned>(*stool),
            Some(format!("{label} on oak v2")),
            "each stool is made on the new plank"
        );
    }
}

/// **A plank asleep while its grain was made again is made again once a chair is made on it.**
///
/// The chair moves from the oak plank to the elm one: nothing depends on oak
/// any more, and it sleeps. Its grain is then made again. The chair moving
/// back onto oak is made on a plank made on the grain the store holds, not
/// on the one oak was cut from before it slept.
#[test]
fn a_plank_asleep_while_its_grain_was_made_again_is_made_again_once_used() {
    let [ash, oak, elm, seat] = [
        "carpentry/ash",
        "carpentry/oak",
        "carpentry/elm",
        "carpentry/seat",
    ]
    .map(AssetUUID::new_v5);
    let mut shop = Carpentry::new(&[seat], &[]);
    shop.land_grain(ash, "ash v1");
    shop.land_plank(oak, "oak", Some(ash));
    shop.land_plank(elm, "elm", None);
    shop.land_chair(seat, "seat", oak);
    play(&mut shop);
    assert_eq!(
        shop.copy::<Joined>(seat).as_deref(),
        Some("seat on oak"),
        "the premise: the chair is made on oak"
    );

    shop.land_chair(seat, "seat", elm);
    play(&mut shop);
    assert_eq!(
        shop.copy::<Joined>(seat).as_deref(),
        Some("seat on elm"),
        "the premise: the chair moved to elm"
    );
    shop.land_grain(ash, "ash v2");
    play(&mut shop);
    assert_eq!(
        shop.copy::<Milled>(ash).as_deref(),
        Some("ash v2"),
        "the premise: the grain is made again"
    );

    shop.land_chair(seat, "seat", oak);
    play(&mut shop);

    let grain = shop
        .store
        .store::<Milled>()
        .read_recovered()
        .generation(&ash);
    let with = shop
        .store
        .ledger::<ResidencyLedger<Sawing>>()
        .lineage
        .made
        .lock_recovered()
        .with_of(&oak);
    assert_eq!(
        with,
        grain.map(|grain| vec![(ash, grain)]),
        "the plank the chair is made on is made on the grain the store holds"
    );
}
