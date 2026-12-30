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

//! **The render domain's GPU copies are a kind of the `loading` family's
//! work**: after the decodes, one unit per copy a residency made on the GPU
//! filed, each made by the make its request carries, with the GPU reach
//! (device, pipeline system, shared samplers), and staged under the lease of
//! its source.
//!
//! `Forge`, a test-only residency, makes its copies off the frame and panics
//! on an ember that cracks; it runs only in a runtime holding an `Anvil`, the
//! resource naming the embers. `Smelter` is registered nowhere: only its
//! requests know it. Neither touches the device.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_core::asset::{
    Asset, AssetHandle, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_core::event::Cursor;
use khora_core::lane::work::{Work, WorkRegistration};
use khora_core::lane::{OutputDeck, Reserve};
use khora_core::renderer::api::gpu_scene::{create_plane, GpuMesh, Mesh};
use khora_core::renderer::api::resource::SamplerId;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::Runtime;
use khora_data::assets::{AssetReferenceRegistration, AssetStore, AssetValueRegistration};
use khora_data::ecs::{AssetRef, DataSystemRegistration, Observer, SystemContext, World};
use khora_data::gpu::SharedSamplers;
use khora_data::gpu::{Gpu, GpuReach};
use khora_data::residency::{
    run_residency_off_frame, take_in_copies, Copies, CopyRequest, MadeCopy, MadeOffFrame,
    MeshOnGpu, ResidencyRegistration, Wanted,
};
use khora_lanes::loading::LOADING;
use khora_lanes::render::GpuCopyWork;

use super::fixtures::{GpuKind, LedgerPipelines, RenderLedger};
use crate::loading::{decoded_uuids, landed, paced, run, rush, uuid, Filed};

/// The sampler the runtime shares as its linear repeating one.
const LINEAR_REPEAT: SamplerId = SamplerId(4242);

khora_core::register_asset_kind!(
    /// A test-only kind: a value an `Anvil` names, its copies made off the frame on the GPU.
    const EMBER = "gpu_copies_ember"
);

khora_core::register_asset_kind!(
    /// A test-only kind: a value only the requests made by hand name.
    const ORE = "gpu_copies_ore"
);

/// An ember: its label, and whether the forge cracks on it.
#[derive(Debug)]
struct Ember {
    label: &'static str,
    cracks: bool,
}

impl Stored for Ember {}

impl Asset for Ember {
    const KIND: AssetKind = EMBER;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

khora_script::inventory::submit!(AssetValueRegistration::of::<Ember>());

/// A copy the forge made: the label of the ember it was made from.
#[derive(Debug)]
struct Glow(&'static str);

impl Stored for Glow {}

/// A resource naming embers: what keeps them wanted.
#[derive(serde::Serialize)]
struct Anvil(Vec<AssetRef<Ember>>);

khora_script::inventory::submit! {
    AssetReferenceRegistration::resource::<Anvil>("GpuCopiesAnvil")
}

/// Embers made into glows off the frame; it panics on an ember that cracks.
struct Forge;

impl Residency for Forge {
    const NAME: &'static str = "gpu_copies_forge";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Ember;
    type Resident = Glow;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        runtime.resources.get::<Anvil>()?;
        runtime
            .backends
            .get::<Arc<dyn GraphicsDevice>>()
            .map(|device| &**device)
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        ember: &Ember,
        _form: (),
        _device: &mut &dyn GraphicsDevice,
    ) -> Result<Glow, ResidencyError> {
        if ember.cracks {
            panic!("the forge cracked on `{}`", ember.label);
        }
        Ok(Glow(ember.label))
    }

    fn release(_glow: &Glow, _device: &mut &dyn GraphicsDevice) {}
}

impl MadeOffFrame for Forge {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

khora_script::inventory::submit! {
    ResidencyRegistration::of::<Forge>(Wanted::Named, &[])
}

/// Ore: its label, and the log of every make of it, with the sampler the make was reached with.
#[derive(Debug)]
struct Ore {
    label: &'static str,
    made: Arc<Mutex<Vec<(&'static str, SamplerId)>>>,
}

impl Stored for Ore {}

impl Asset for Ore {
    const KIND: AssetKind = ORE;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

khora_script::inventory::submit!(AssetValueRegistration::of::<Ore>());

/// A copy the smelter made; the ore's log says what it was made from.
#[derive(Debug)]
struct Ingot;

impl Stored for Ingot {}

/// Ore made into ingots off the frame, on the whole GPU reach; never registered.
struct Smelter;

impl Residency for Smelter {
    const NAME: &'static str = "gpu_copies_smelter";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Ore;
    type Resident = Ingot;
    type Form = ();
    type Target<'a> = GpuReach<'a>;

    fn target(_runtime: &Runtime) -> Option<GpuReach<'_>> {
        None
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        ore: &Ore,
        _form: (),
        reach: &mut GpuReach<'_>,
    ) -> Result<Ingot, ResidencyError> {
        ore.made
            .lock()
            .expect("the ore's log")
            .push((ore.label, reach.samplers.linear_repeat));
        Ok(Ingot)
    }

    fn release(_ingot: &Ingot, _reach: &mut GpuReach<'_>) {}
}

impl MadeOffFrame for Smelter {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> GpuReach<'a> {
        *reach
    }
}

/// A runtime wired as [`Filed`], with an asset store, the reserve, an anvil
/// naming the embers, and the GPU reach: a recording device, a pipeline
/// system and the shared samplers.
struct Forged {
    filed: Filed,
    store: AssetStore,
    reserve: Reserve,
    device: Arc<RenderLedger>,
    world: World,
}

impl Forged {
    /// The decoder knows every asset of `paths`; the anvil names `named`.
    fn new(paths: &[&str], named: &[AssetUUID]) -> Self {
        let mut forged = Self::without_gpu(paths, named);
        let runtime = &mut forged.filed.runtime;
        runtime
            .backends
            .insert(Arc::clone(&forged.device) as Arc<dyn GraphicsDevice>);
        runtime
            .resources
            .insert(Arc::new(LedgerPipelines::default()) as Arc<dyn PipelineSystem>);
        runtime.resources.insert(SharedSamplers {
            linear_repeat: LINEAR_REPEAT,
        });
        forged
    }

    /// As [`new`](Self::new), but the runtime holds no part of the GPU reach.
    fn without_gpu(paths: &[&str], named: &[AssetUUID]) -> Self {
        let mut filed = Filed::knowing(paths);
        let store = AssetStore::new();
        let reserve = Reserve::new();
        filed.runtime.resources.insert(store.clone());
        filed.runtime.resources.insert(reserve.clone());
        filed.runtime.resources.insert(Anvil(
            named.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
        Self {
            filed,
            store,
            reserve,
            device: Arc::new(RenderLedger::default()),
            world: World::new(),
        }
    }

    /// Lands an ember labelled `label` under `uuid`, cracking the forge when `cracks`.
    fn land(&self, uuid: AssetUUID, label: &'static str, cracks: bool) {
        self.store
            .store::<Ember>()
            .write()
            .expect("the ember store")
            .insert(uuid, AssetHandle::new(Ember { label, cracks }));
    }

    /// The generation of the source of kind `T` held under `uuid`.
    fn generation<T: Asset>(&self, uuid: AssetUUID) -> u64 {
        self.store
            .store::<T>()
            .read()
            .expect("the source store")
            .generation(&uuid)
            .expect("the store holds the source")
    }

    /// Files the copy of the ember held under `uuid` by hand, as the runner files it.
    fn file(&self, uuid: AssetUUID) {
        let generation = self.generation::<Ember>(uuid);
        self.filed.copies.send(CopyRequest::<Gpu>::of::<Forge>(
            uuid,
            generation,
            Vec::new(),
        ));
    }

    /// Runs the data system `name` once, as the scheduler runs it.
    fn run_system(&mut self, name: &'static str) {
        let system = khora_script::inventory::iter::<DataSystemRegistration>
            .into_iter()
            .find(|system| system.name == name)
            .unwrap_or_else(|| panic!("`{name}` is registered"));
        let observer = Observer::DataSystem(name);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let tick = self.world.begin_run();
        (system.run)(
            &mut self.world,
            &self.filed.runtime,
            &mut OutputDeck::new(),
            ctx,
        );
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
    }

    /// Runs the forge's residency once, as the scheduler runs its data system.
    fn run_forge(&mut self) {
        let observer = Observer::DataSystem(Forge::NAME);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let tick = self.world.begin_run();
        run_residency_off_frame::<Forge>(
            &mut self.world,
            &self.filed.runtime,
            &mut OutputDeck::new(),
            ctx,
        );
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
    }

    /// The uuids of the copies waiting in the GPU's channel, in order, left there.
    fn waiting_copies(&self) -> Vec<AssetUUID> {
        self.filed
            .copies
            .read(&mut Cursor::default())
            .iter()
            .map(|request| request.uuid)
            .collect()
    }

    /// The label of the glow the store holds for `uuid`.
    fn glow(&self, uuid: AssetUUID) -> Option<&'static str> {
        self.store
            .store::<Glow>()
            .read()
            .expect("the glow store")
            .get(&uuid)
            .map(|glow| glow.0)
    }

    /// Whether the store holds a GPU mesh for `uuid`.
    fn has_gpu_mesh(&self, uuid: AssetUUID) -> bool {
        self.store
            .store::<GpuMesh>()
            .read()
            .expect("the GPU mesh store")
            .contains(&uuid)
    }
}

/// Returns the names of the `loading` family's kinds of work, in the order they are done.
fn kinds_in_order() -> Vec<&'static str> {
    WorkRegistration::in_order(LOADING)
        .iter()
        .map(|kind| kind.name)
        .collect()
}

/// **A GPU copy is made by the kind the render domain registers.** A mesh an
/// entity names is filed by its residency on the GPU's channel, not made on
/// the frame; the `loading` family's run makes it through `GpuCopyWork` on the
/// runtime's device, and the boundary lands it in the store.
#[test]
fn a_gpu_copy_is_made_by_the_kind_the_render_domain_registers() {
    assert!(
        kinds_in_order().contains(&GpuCopyWork::NAME),
        "the GPU copies are a kind of the family's work: {:?}",
        kinds_in_order()
    );
    let plane = uuid("meshes/plane");
    let mut forged = Forged::new(&[], &[]);
    forged
        .store
        .store::<Mesh>()
        .write()
        .expect("the mesh store")
        .insert(plane, AssetHandle::new(create_plane(1.0, 0.0)));
    forged.world.spawn(AssetRef::<Mesh>::Asset(plane));

    forged.run_system(MeshOnGpu::NAME);
    assert!(!forged.has_gpu_mesh(plane), "the frame makes no mesh copy");
    let filed: Vec<(AssetUUID, &'static str)> = forged
        .filed
        .copies
        .read(&mut Cursor::default())
        .iter()
        .map(|request| (request.uuid, request.residency))
        .collect();
    assert_eq!(
        filed,
        vec![(plane, MeshOnGpu::NAME)],
        "the mesh residency files its copy on the GPU's channel"
    );

    let staging = run(&mut rush(), &forged.filed, None);
    forged.reserve.receive(staging);
    assert_eq!(
        forged.reserve.len::<MadeCopy>(),
        1,
        "the GPU copies kind made it"
    );
    take_in_copies(&forged.filed.runtime);

    assert!(forged.has_gpu_mesh(plane), "the mesh copy lands");
    let buffers: Vec<String> = forged
        .device
        .lane_made_of(GpuKind::Buffer)
        .into_iter()
        .map(|made| made.label)
        .collect();
    assert!(
        buffers.iter().any(|label| label == "Mesh Vertex Buffer"),
        "made on the runtime's device: {buffers:?}"
    );
}

/// **A request carries its maker.** A copy of `Smelter`, which no
/// registration names, is filed by hand: the GPU copies kind makes it by the
/// make the request carries, on the whole GPU reach — the shared samplers
/// included — and stages it.
#[test]
fn a_request_carries_its_maker() {
    assert!(
        ResidencyRegistration::named(Smelter::NAME).is_none(),
        "the premise: no registration names the smelter"
    );
    let ore = uuid("ores/iron");
    let made = Arc::new(Mutex::new(Vec::new()));
    let forged = Forged::new(&[], &[]);
    forged
        .store
        .store::<Ore>()
        .write()
        .expect("the ore store")
        .insert(
            ore,
            AssetHandle::new(Ore {
                label: "iron",
                made: Arc::clone(&made),
            }),
        );
    forged.filed.copies.send(CopyRequest::<Gpu>::of::<Smelter>(
        ore,
        forged.generation::<Ore>(ore),
        Vec::new(),
    ));

    let reserve = landed([run(&mut rush(), &forged.filed, None)]);

    assert_eq!(
        *made.lock().expect("the ore's log"),
        vec![("iron", LINEAR_REPEAT)],
        "made once, by the smelter's make, reached with the shared samplers"
    );
    assert_eq!(reserve.len::<MadeCopy>(), 1, "the copy is staged");
    assert!(forged.filed.copies.is_empty(), "the request was taken");
}

/// **The GPU copies run after the decodes, and paced takes what fits.** Only the
/// search for the ids no one names comes after them. Lent 9 ms, with two assets (4 ms
/// each) and two copies (1 ms each) waiting, paced decodes both assets and
/// makes the first copy; the second goes back to its channel.
#[test]
fn gpu_copies_run_after_the_decodes_and_paced_takes_what_fits() {
    assert_eq!(
        kinds_in_order(),
        vec![
            "indexes",
            "scenes",
            "follows",
            "compiles",
            "saves",
            "zone sheets",
            "decodes",
            GpuCopyWork::NAME,
            "sleep sweeps",
        ],
        "the GPU copies after the decodes, and only what no one waits for after them"
    );

    let (first, second) = (uuid("embers/first"), uuid("embers/second"));
    let forged = Forged::new(&["a.obj", "b.png"], &[first, second]);
    forged.land(first, "first", false);
    forged.land(second, "second", false);
    forged.filed.file_assets(&["a.obj", "b.png"]);
    forged.file(first);
    forged.file(second);

    let reserve = landed([run(
        &mut paced(),
        &forged.filed,
        Some(Duration::from_millis(9)),
    )]);

    assert_eq!(
        decoded_uuids(&reserve),
        vec![uuid("a.obj"), uuid("b.png")],
        "the decodes first"
    );
    assert_eq!(
        reserve.len::<MadeCopy>(),
        1,
        "then the one copy the budget still covers"
    );
    assert_eq!(
        forged.waiting_copies(),
        vec![second],
        "the other copy goes back to its channel"
    );
}

/// **A copy whose make panics is refused alone.** The runner files two
/// copies, and the forge cracks on one. The run still records; the decode
/// beside it and the other copy are staged and the other copy lands; the
/// cracked one lands nothing, is refused, and is filed again on the next run.
#[test]
fn a_copy_whose_make_panics_is_refused_alone() {
    let (sound, cracked) = (uuid("embers/sound"), uuid("embers/cracked"));
    let mut forged = Forged::new(&["a.obj"], &[sound, cracked]);
    forged.land(cracked, "cracked", true);
    forged.land(sound, "sound", false);
    forged.filed.file_assets(&["a.obj"]);
    forged.run_forge();
    let mut filed = forged.waiting_copies();
    filed.sort();
    let mut both = vec![sound, cracked];
    both.sort();
    assert_eq!(filed, both, "the premise: the runner filed both copies");

    let mut lane = rush();
    let staging = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(&mut lane, &forged.filed, None)
    }))
    .expect("the make's panic stays within its own copy");
    forged.reserve.receive(staging);

    assert_eq!(
        decoded_uuids(&forged.reserve),
        vec![uuid("a.obj")],
        "the decode beside the panic is staged"
    );
    assert_eq!(
        forged.reserve.len::<MadeCopy>(),
        2,
        "each copy is answered, the cracked one too"
    );
    take_in_copies(&forged.filed.runtime);
    assert_eq!(forged.glow(sound), Some("sound"), "the other copy lands");
    assert_eq!(forged.glow(cracked), None, "the cracked copy lands nothing");

    forged.run_forge();
    assert_eq!(
        forged.waiting_copies(),
        vec![cracked],
        "the cracked copy was refused, and is filed again on the next run"
    );
}

/// **A copy waits in its mailbox while the runtime has no device.** A
/// runtime with no GPU still loads: the decode is done, no copy is made, and
/// the copy request is left in its channel.
#[test]
fn a_copy_waits_in_its_mailbox_while_the_runtime_has_no_device() {
    assert!(
        kinds_in_order().contains(&GpuCopyWork::NAME),
        "the premise: the GPU copies are a kind of the family's work: {:?}",
        kinds_in_order()
    );
    let filed = Filed::knowing(&["a.obj"]);
    filed.file_assets(&["a.obj"]);
    filed.copies.send(CopyRequest::<Gpu>::of::<Forge>(
        uuid("embers/any"),
        1,
        Vec::new(),
    ));

    let reserve = landed([run(&mut rush(), &filed, None)]);

    assert_eq!(
        decoded_uuids(&reserve),
        vec![uuid("a.obj")],
        "the decode is done"
    );
    assert!(reserve.is_empty::<MadeCopy>(), "no copy without a device");
    assert_eq!(
        filed
            .copies
            .read(&mut Cursor::default())
            .iter()
            .map(|request| request.uuid)
            .collect::<Vec<_>>(),
        vec![uuid("embers/any")],
        "the copy waits in its channel"
    );
}

/// **A copy waits in its mailbox while the GPU reach is not whole.** The
/// runtime holds the store and the device but lacks the pipeline system, or
/// the shared samplers: no copy is made, and the request is left in its
/// channel.
#[test]
fn a_copy_waits_in_its_mailbox_while_the_gpu_reach_is_not_whole() {
    let ember = uuid("embers/waiting");
    for missing in ["the pipeline system", "the shared samplers"] {
        let mut forged = Forged::new(&[], &[ember]);
        match missing {
            "the pipeline system" => {
                forged
                    .filed
                    .runtime
                    .resources
                    .remove::<Arc<dyn PipelineSystem>>();
            }
            _ => {
                forged.filed.runtime.resources.remove::<SharedSamplers>();
            }
        }
        forged.land(ember, "waiting", false);
        forged.file(ember);

        let reserve = landed([run(&mut rush(), &forged.filed, None)]);

        assert!(reserve.is_empty::<MadeCopy>(), "no copy without {missing}");
        assert_eq!(
            forged.waiting_copies(),
            vec![ember],
            "the copy waits in its channel without {missing}"
        );
    }
}
