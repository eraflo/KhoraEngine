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

//! **The `loading` family makes the device copies a residency filed**, after
//! the decodes, one unit each, staged under the lease of its source.
//!
//! `Forge`, a test-only residency, makes its copies off the frame and panics on
//! an ember that cracks. It runs only in a runtime holding an `Anvil`, the
//! resource naming the embers; its target is a device it never touches.

use std::sync::Arc;
use std::time::Duration;

use khora_core::asset::{
    Asset, AssetHandle, AssetKind, AssetUUID, NamedAsset, NoLocalSource, Stored,
};
use khora_core::event::Cursor;
use khora_core::lane::work::WorkRegistration;
use khora_core::lane::{OutputDeck, Reserve};
use khora_core::math::dimension::{Extent3D, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutId, CommandBufferId,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, PipelineLayoutDescriptor, PipelineLayoutId,
    RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, SamplerDescriptor, SamplerId, TextureDescriptor, TextureFormat,
    TextureId, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::CommandEncoder;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{CopyTarget, DeviceClass, Residency, ResidencyError};
use khora_data::assets::{AssetReferenceRegistration, AssetStore, AssetValueRegistration};
use khora_data::ecs::{AssetRef, Observer, SystemContext, World};
use khora_data::residency::{
    run_residency, take_in_copies, CopyRequest, MadeCopy, ResidencyRegistration, Wanted,
};
use khora_lanes::loading::LOADING;

use super::{decoded_uuids, landed, paced, run, rush, uuid, Filed};

khora_core::register_asset_kind!(
    /// A test-only kind: a value an `Anvil` names, its copies made by the `loading` family.
    const EMBER = "loading_copies_ember"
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
    AssetReferenceRegistration::resource::<Anvil>("LoadingCopiesAnvil")
}

/// A device nothing is made on: the forge only names it.
#[derive(Debug)]
struct Untouched;

impl GraphicsDevice for Untouched {
    fn create_shader_module(
        &self,
        _d: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_shader_module(&self, _id: ShaderModuleId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_render_pipeline(
        &self,
        _d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_pipeline_layout(
        &self,
        _d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_render_pipeline(&self, _id: RenderPipelineId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_compute_pipeline(
        &self,
        _d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_compute_pipeline(&self, _id: ComputePipelineId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_bind_group(&self, _d: &BindGroupDescriptor) -> Result<BindGroupId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_bind_group(&self, _id: BindGroupId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_buffer(&self, _d: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_buffer_with_data(
        &self,
        _d: &BufferDescriptor,
        _data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_buffer(&self, _id: BufferId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn write_buffer(&self, _id: BufferId, _offset: u64, _data: &[u8]) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        unreachable!("the forge reaches no device")
    }
    fn create_texture(&self, _d: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_texture(&self, _id: TextureId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn write_texture(
        &self,
        _id: TextureId,
        _data: &[u8],
        _bytes_per_row: Option<u32>,
        _offset: Origin3D,
        _size: Extent3D,
    ) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_texture_view(
        &self,
        _texture: TextureId,
        _d: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_texture_view(&self, _id: TextureViewId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_sampler(&self, _d: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn destroy_sampler(&self, _id: SamplerId) -> Result<(), ResourceError> {
        unreachable!("the forge reaches no device")
    }
    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        unreachable!("the forge reaches no device")
    }
    fn submit_command_buffer(&self, _command_buffer: CommandBufferId) {
        unreachable!("the forge reaches no device")
    }
    fn get_surface_format(&self) -> Option<TextureFormat> {
        None
    }
    fn get_surface_size(&self) -> (u32, u32) {
        (0, 0)
    }
    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        unreachable!("the forge reaches no device")
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        false
    }
}

/// Embers made into glows off the frame; it panics on an ember that cracks.
struct Forge;

impl Residency for Forge {
    const NAME: &'static str = "loading_copies_forge";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Ember;
    type Resident = Glow;
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &khora_core::Runtime) -> Option<&dyn GraphicsDevice> {
        runtime.resources.get::<Anvil>()?;
        runtime
            .backends
            .get::<Arc<dyn GraphicsDevice>>()
            .map(|device| &**device)
    }

    fn copy_target<'a>(from: &CopyTarget<'a>) -> Option<&'a dyn GraphicsDevice> {
        Some(from.device)
    }

    fn make(ember: &Ember, _device: &mut &dyn GraphicsDevice) -> Result<Glow, ResidencyError> {
        if ember.cracks {
            panic!("the forge cracked on `{}`", ember.label);
        }
        Ok(Glow(ember.label))
    }

    fn release(_glow: &Glow, _device: &mut &dyn GraphicsDevice) {}
}

khora_script::inventory::submit! {
    ResidencyRegistration::of::<Forge>(Wanted::Named, &[])
}

/// A runtime wired as [`Filed`], with an asset store, a device, the reserve
/// and an anvil naming `named`: what the copies are made from and on.
struct Forged {
    filed: Filed,
    store: AssetStore,
    reserve: Reserve,
    world: World,
}

impl Forged {
    /// The decoder knows every asset of `paths`; the anvil names `named`.
    fn new(paths: &[&str], named: &[AssetUUID]) -> Self {
        let mut filed = Filed::knowing(paths);
        let store = AssetStore::new();
        let reserve = Reserve::new();
        filed.runtime.resources.insert(store.clone());
        filed.runtime.resources.insert(reserve.clone());
        filed.runtime.resources.insert(Anvil(
            named.iter().map(|uuid| AssetRef::Asset(*uuid)).collect(),
        ));
        filed
            .runtime
            .backends
            .insert(Arc::new(Untouched) as Arc<dyn GraphicsDevice>);
        Self {
            filed,
            store,
            reserve,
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

    /// Files the copy of the ember held under `uuid` by hand, as the runner files it.
    fn file(&self, uuid: AssetUUID) {
        let generation = self
            .store
            .store::<Ember>()
            .read()
            .expect("the ember store")
            .generation(&uuid)
            .expect("the store holds the ember");
        self.filed.copies.send(CopyRequest {
            uuid,
            residency: Forge::NAME,
            generation,
            with: Vec::new(),
        });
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
        run_residency::<Forge>(
            &mut self.world,
            &self.filed.runtime,
            &mut OutputDeck::new(),
            ctx,
        );
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
    }

    /// The uuids of the copies waiting in the channel, in order, left there.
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
}

/// Returns the names of the `loading` family's kinds of work, in the order they are done.
fn kinds_in_order() -> Vec<&'static str> {
    WorkRegistration::in_order(LOADING)
        .iter()
        .map(|kind| kind.name)
        .collect()
}

/// **The copies run after the decodes, and paced takes what fits.** The
/// copies are the family's last kind of work. Lent 9 ms, with two assets
/// (4 ms each) and two copies (1 ms each) waiting, paced decodes both assets
/// and makes the first copy; the second goes back to its channel.
#[test]
fn copies_run_after_the_decodes_and_paced_takes_what_fits() {
    assert_eq!(
        kinds_in_order(),
        vec!["indexes", "scenes", "compiles", "decodes", "copies"],
        "the copies last, after the decodes"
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
        kinds_in_order().contains(&"copies"),
        "the premise: the copies are a kind of the family's work: {:?}",
        kinds_in_order()
    );
    let filed = Filed::knowing(&["a.obj"]);
    filed.file_assets(&["a.obj"]);
    filed.copies.send(CopyRequest {
        uuid: uuid("embers/any"),
        residency: Forge::NAME,
        generation: 1,
        with: Vec::new(),
    });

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
