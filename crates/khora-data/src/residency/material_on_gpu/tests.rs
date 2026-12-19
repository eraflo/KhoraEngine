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

//! The material residency, with the texture residency it binds: each texture
//! uploaded once per form it is read in and shared, materials made off the
//! frame on their textures' views, chained in the pass that makes their
//! textures, what a refused build gives back, replaced and gone copies, a
//! resync and the eviction.

use std::sync::Arc;

use khora_core::asset::{Asset, AssetHandle, AssetUUID, Material, StandardMaterial};
use khora_core::ecs::entity::EntityId;
use khora_core::event::Channel;
use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::math::Extent3D;
use khora_core::renderer::api::command::{BindGroupLayoutEntry, BindGroupLayoutId};
use khora_core::renderer::api::material::bindings::flag;
use khora_core::renderer::api::material::GpuMaterial;
use khora_core::renderer::api::pipeline::{
    ComputePipelineId, ComputePipelineSpec, LayoutKey, PipelineSpec, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, SamplerId, TextureDimension, TextureFormat, TextureId, TextureUsage,
    TextureViewId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::error::RenderError;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{Form, Needed, Residency};
use khora_core::sync::RwLockExt;
use khora_core::Runtime;

use crate::assets::AssetEviction;
use crate::assets::{AssetStore, ARRIVALS_KEPT};
use crate::ecs::{AssetRef, DataSystemRegistration, Observer, SystemContext, World};
use crate::gpu::tests::device::{
    BoundEntry, Destroyed, LayoutOnlyPipelines, RecordingDevice, MATERIAL_LAYOUT,
};
use crate::gpu::tests::free_unnamed_at_once;
use crate::gpu::{Gpu, GpuReach, SharedSamplers};
use crate::residency::{
    take_in_copies, CopyRequest, GpuTexture, MaterialOnGpu, ResidencyLedger, TextureForm,
    TextureOnGpu,
};

/// How many engine frames a test waits, at most, for the copies to settle.
const MOST_TICKS: usize = 16;

// The engine's unlit draws read every named material on the CPU, so its bytes
// are never shed; these tests, which hold no asset service to read one again,
// declare the same reader.
inventory::submit!(
    crate::assets::CpuReaderRegistration::of::<Box<dyn Material>>(
        "material_on_gpu_tests",
        crate::residency::Wanted::Named
    )
);

/// The registered data system called `name`.
fn system(name: &'static str) -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is registered"))
}

/// A decoded 8-bit RGBA texture of `width` × 1, as the image decoder hands it
/// over (the material slot picks its colour space).
fn rgba8_texture(width: u32) -> AssetHandle<CpuTexture> {
    AssetHandle::new(CpuTexture {
        pixels: vec![255; (width * 4) as usize],
        size: Extent3D {
            width,
            height: 1,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
    })
}

/// A pipeline system that refuses every material layout; the textures' mip
/// chains get theirs.
struct RefusingLayouts;

impl PipelineSystem for RefusingLayouts {
    fn layout(
        &self,
        _device: &dyn GraphicsDevice,
        _key: LayoutKey,
        _variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        Err(RenderError::Internal("no material layout".into()))
    }
    fn inline_layout(
        &self,
        device: &dyn GraphicsDevice,
        label: &'static str,
        entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        LayoutOnlyPipelines.inline_layout(device, label, entries)
    }
    fn pipeline(
        &self,
        device: &dyn GraphicsDevice,
        spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        LayoutOnlyPipelines.pipeline(device, spec)
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        unreachable!("the material residency builds no pipeline")
    }
}

/// A pipeline system that refuses the layout of a material with a normal map;
/// the textures' mip chains get theirs.
struct RefusingNormalMaps;

impl PipelineSystem for RefusingNormalMaps {
    fn layout(
        &self,
        device: &dyn GraphicsDevice,
        key: LayoutKey,
        variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        if variant.has_flag(flag::HAS_NORMAL_MAP) {
            return Err(RenderError::Internal("no normal-mapped layout".into()));
        }
        LayoutOnlyPipelines.layout(device, key, variant)
    }
    fn inline_layout(
        &self,
        device: &dyn GraphicsDevice,
        label: &'static str,
        entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        LayoutOnlyPipelines.inline_layout(device, label, entries)
    }
    fn pipeline(
        &self,
        device: &dyn GraphicsDevice,
        spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        LayoutOnlyPipelines.pipeline(device, spec)
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        unreachable!("the material residency builds no pipeline")
    }
}

/// A material whose copies alive are counted by the marker each holds.
#[derive(Clone)]
struct Counted {
    /// Held only to be counted.
    _alive: Arc<()>,
}

impl khora_core::asset::Stored for Counted {}
impl Material for Counted {
    fn hash_content(&self, hasher: &mut khora_core::asset::ContentHasher) {
        hasher.write_str("Counted");
    }
}

/// A world and a runtime holding the asset store, the reserve, the eviction
/// and the whole GPU reach — a recording device, a pipeline system and the
/// shared samplers.
///
/// Each tick plays one engine frame: the boundary lands what was made off
/// the frame, the residencies run, the GPU's kind of work makes what they
/// filed, and the maintenance ends the frame.
struct Studio {
    store: AssetStore,
    device: Arc<RecordingDevice>,
    pipelines: Arc<dyn PipelineSystem>,
    samplers: SharedSamplers,
    reserve: Reserve,
    eviction: AssetEviction,
    runtime: Runtime,
    world: World,
}

impl Studio {
    /// A studio whose copies are made off the frame, on layouts that accept every material.
    fn new() -> Self {
        Self::with_pipelines(Arc::new(LayoutOnlyPipelines))
    }

    /// A studio whose copies are made off the frame, on the layouts of `pipelines`.
    fn with_pipelines(pipelines: Arc<dyn PipelineSystem>) -> Self {
        Self::off_the_frame_on(pipelines, RecordingDevice::default())
    }

    /// A studio whose copies are made off the frame, on `device`, on layouts that accept every material.
    fn on_device(device: RecordingDevice) -> Self {
        Self::off_the_frame_on(Arc::new(LayoutOnlyPipelines), device)
    }

    /// A studio whose copies are made off the frame, on `device` and the layouts of `pipelines`.
    fn off_the_frame_on(pipelines: Arc<dyn PipelineSystem>, device: RecordingDevice) -> Self {
        let mut studio = Self::on_the_frame_on(pipelines, device);
        studio
            .runtime
            .resources
            .insert(CopyRequest::<Gpu>::channel());
        studio
    }

    /// A studio with no copy channel, on `device`: its copies are made on the frame.
    fn on_the_frame_on(pipelines: Arc<dyn PipelineSystem>, device: RecordingDevice) -> Self {
        let store = AssetStore::new();
        let device = Arc::new(device);
        let reserve = Reserve::new();
        let samplers = SharedSamplers {
            linear_repeat: SamplerId(7),
        };
        let mut runtime = Runtime::default();
        runtime.resources.insert(Arc::clone(&pipelines));
        runtime.resources.insert(samplers);
        runtime.resources.insert(store.clone());
        runtime.resources.insert(reserve.clone());
        runtime
            .backends
            .insert(Arc::clone(&device) as Arc<dyn GraphicsDevice>);
        free_unnamed_at_once(&mut runtime);
        Self {
            store,
            device,
            pipelines,
            samplers,
            reserve,
            eviction: AssetEviction::new(),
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
    }

    /// The residencies of one frame, in their order: textures, then materials.
    fn frame(&mut self) {
        self.run(TextureOnGpu::NAME);
        self.run(MaterialOnGpu::NAME);
    }

    /// Lands what the reserve holds, as the frame's boundary does.
    fn intake(&self) {
        take_in_copies(&self.runtime);
    }

    /// Makes every request filed, as the GPU's kind of work does, and hands
    /// them to the reserve; returns the residency of each.
    fn make_filed(&self) -> Vec<&'static str> {
        let (staging, residencies) = self.stage_filed();
        self.reserve.receive(staging);
        residencies
    }

    /// Makes every request filed, as the GPU's kind of work does, each pass
    /// staged under its request's lease, not handed to the reserve yet;
    /// returns the staging and the residency of each request.
    fn stage_filed(&self) -> (Staging, Vec<&'static str>) {
        let mut staging = Staging::new();
        let mut residencies = Vec::new();
        let Some(channel) = self.runtime.resources.get::<Channel<CopyRequest<Gpu>>>() else {
            return (staging, residencies);
        };
        let reach = GpuReach {
            device: &*self.device,
            pipelines: &*self.pipelines,
            samplers: &self.samplers,
        };
        for request in channel.drain() {
            residencies.push(request.residency);
            let (made, lease) = request.make(&self.store, &reach);
            match lease {
                Some(lease) => staging.stage_while(made, lease),
                None => staging.stage(made),
            }
        }
        (staging, residencies)
    }

    /// The end-of-frame maintenance.
    fn maintenance(&mut self) {
        self.eviction.tick(&self.world, &self.runtime);
    }

    /// Plays one engine frame; returns the residency of each copy filed in it.
    fn tick(&mut self) -> Vec<&'static str> {
        self.intake();
        self.frame();
        let filed = self.make_filed();
        self.maintenance();
        filed
    }

    /// Plays `count` engine frames.
    fn ticks(&mut self, count: usize) {
        for _ in 0..count {
            self.tick();
        }
    }

    /// Plays engine frames until two in a row file nothing.
    fn settle(&mut self) {
        let mut quiet = 0;
        for _ in 0..MOST_TICKS {
            quiet = if self.tick().is_empty() { quiet + 1 } else { 0 };
            if quiet == 2 {
                return;
            }
        }
        panic!("the copies still move after {MOST_TICKS} frames");
    }

    /// Lands a decoded `width` × 1 texture under `uuid`, as the decodes do.
    fn land_texture(&self, uuid: AssetUUID, width: u32) {
        self.store
            .store::<CpuTexture>()
            .write_recovered()
            .insert(uuid, rgba8_texture(width));
    }

    /// Takes the texture held under `uuid` out of the store.
    fn remove_texture(&self, uuid: AssetUUID) {
        self.store
            .store::<CpuTexture>()
            .write_recovered()
            .remove(&uuid);
    }

    /// Lands `material` under `uuid`.
    fn land_material(&self, uuid: AssetUUID, material: impl Material) {
        self.store
            .store::<Box<dyn Material>>()
            .write_recovered()
            .insert(
                uuid,
                AssetHandle::new(Box::new(material) as Box<dyn Material>),
            );
    }

    /// Spawns an entity naming the material `uuid`.
    fn name(&mut self, uuid: AssetUUID) -> EntityId {
        self.world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid))
    }

    /// The GPU copy of the material `uuid`, if the store holds one.
    fn gpu_material(&self, uuid: AssetUUID) -> Option<GpuMaterial> {
        self.store
            .store::<GpuMaterial>()
            .read_recovered()
            .get(&uuid)
            .map(|copy| (**copy).clone())
    }

    /// The GPU copy of the texture `uuid` in `form`, if the store holds one.
    fn gpu_texture(&self, uuid: AssetUUID, form: TextureForm) -> Option<GpuTexture> {
        self.store
            .store::<GpuTexture>()
            .read_recovered()
            .get(&AssetUUID::form_of(uuid, form.label()))
            .map(|copy| **copy)
    }

    /// How many copies of `R` wait for the next maintenance to be released.
    fn retired<R: Residency>(&self) -> usize {
        self.store.ledger::<ResidencyLedger<R>>().retired_count()
    }

    /// The texture the device uploaded `width` texels wide; the test uploads one of that width.
    fn uploaded_of_width(&self, width: u32) -> TextureId {
        let uploads: Vec<TextureId> = self
            .device
            .textures()
            .iter()
            .filter(|texture| texture.size.width == width)
            .map(|texture| texture.id)
            .collect();
        match uploads.as_slice() {
            [upload] => *upload,
            _ => panic!("one texture {width} wide is uploaded, not {uploads:?}"),
        }
    }

    /// The entries of every material bind group made, in creation order.
    ///
    /// The textures' mip chains make bind groups of their own, on another layout.
    fn material_bind_groups(&self) -> Vec<Vec<BoundEntry>> {
        self.device.bind_groups_on(MATERIAL_LAYOUT)
    }

    /// Returns whether the device was asked to destroy `what`.
    fn destroyed(&self, what: Destroyed) -> bool {
        self.device.destroyed().contains(&what)
    }

    /// Asserts the stored copy of the material `uuid` is whole: its bind
    /// group, its buffer and every view it binds, with its texture, still live
    /// on the device.
    fn assert_drawable(&self, uuid: AssetUUID, when: &str) {
        let Some(material) = self.gpu_material(uuid) else {
            panic!("{when}: the material {uuid:?} has no GPU copy to draw");
        };
        assert!(
            !self.destroyed(Destroyed::BindGroup(material.bind_group))
                && !self.destroyed(Destroyed::Buffer(material.uniform_buffer)),
            "{when}: the material {uuid:?} drawn was given back"
        );
        let bindings = material.bindings();
        for view in [
            bindings.base_color,
            bindings.metallic_roughness,
            bindings.normal,
            bindings.emissive,
            bindings.occlusion,
            bindings.specular,
            bindings.specular_color,
        ]
        .into_iter()
        .flatten()
        {
            assert!(
                !self.destroyed(Destroyed::View(view)),
                "{when}: the material {uuid:?} binds a view given back"
            );
            let texture = self
                .device
                .texture_of_view(view)
                .expect("the view was made on this device");
            assert!(
                !self.destroyed(Destroyed::Texture(texture)),
                "{when}: the material {uuid:?} binds a texture given back"
            );
        }
    }
}

/// A material reading `texture` as its base colour.
fn coloured_with(texture: AssetUUID) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(texture),
        ..Default::default()
    }
}

/// A material reading `texture` as its normal map.
fn bumped_with(texture: AssetUUID) -> StandardMaterial {
    StandardMaterial {
        normal_map: Some(texture),
        ..Default::default()
    }
}

// --- What a material needs ----------------------------------------------

/// **A material needs each slot's texture in the form its slot reads it.**
///
/// Colour maps (base colour, emissive, specular colour) are read as sRGB;
/// the normal map as a normal map; the other data maps (metallic-roughness,
/// occlusion, specular strength) as linear, the texture's base form.
#[test]
fn a_material_needs_each_slots_texture_in_its_slots_form() {
    let texture = |name: &str| AssetUUID::new_v5(name);
    let material: Box<dyn Material> = Box::new(StandardMaterial {
        base_color_texture: Some(texture("base")),
        metallic_roughness_texture: Some(texture("metal")),
        normal_map: Some(texture("normal")),
        emissive_texture: Some(texture("glow")),
        occlusion_map: Some(texture("occlusion")),
        specular_texture: Some(texture("specular")),
        specular_color_texture: Some(texture("specular colour")),
        ..Default::default()
    });

    let mut needed = Vec::new();
    MaterialOnGpu::needs(&material, &mut needed);

    let kind = <CpuTexture as Asset>::KIND;
    let srgb = TextureForm::Srgb.label();
    let linear = TextureForm::Linear.label();
    let normal = TextureForm::Normal.label();
    let mut expected = vec![
        Needed::in_form(kind, texture("base"), srgb),
        Needed::in_form(kind, texture("metal"), linear),
        Needed::in_form(kind, texture("normal"), normal),
        Needed::in_form(kind, texture("glow"), srgb),
        Needed::in_form(kind, texture("occlusion"), linear),
        Needed::in_form(kind, texture("specular"), linear),
        Needed::in_form(kind, texture("specular colour"), srgb),
    ];
    let order = |needed: &Needed| (needed.uuid, needed.form);
    needed.sort_by_key(order);
    expected.sort_by_key(order);
    assert_eq!(needed, expected);
}

/// **The normal slot reads the normal form.**
///
/// A material with a normal map asks for the texture's `"normal"` copy, whose
/// mips are renormalised, and binds that copy's view.
#[test]
fn the_normal_slot_reads_the_normal_form() {
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let value: Box<dyn Material> = Box::new(bumped_with(bumps));
    let mut needed = Vec::new();
    MaterialOnGpu::needs(&value, &mut needed);
    assert_eq!(
        needed,
        vec![Needed::in_form(
            <CpuTexture as Asset>::KIND,
            bumps,
            TextureForm::Normal.label()
        )],
        "the normal map is needed in the normal form"
    );

    let mut studio = Studio::new();
    let material = AssetUUID::new_v5("materials/bumped.kmat");
    studio.land_texture(bumps, 4);
    studio.land_material(material, bumped_with(bumps));
    studio.name(material);
    studio.settle();

    let normal = studio
        .gpu_texture(bumps, TextureForm::Normal)
        .expect("the texture's normal copy is stored");
    assert_eq!(
        studio
            .gpu_material(material)
            .and_then(|made| made.normal_view),
        Some(normal.view),
        "the material binds the normal copy's view"
    );
    assert_eq!(
        studio.gpu_texture(bumps, TextureForm::Linear),
        None,
        "no linear copy is made for a normal map"
    );
    studio.assert_drawable(material, "settled");
}

// --- Shared textures ------------------------------------------------------

/// **A texture two materials name is uploaded once.**
///
/// Both read it as their base colour: they bind the view of its one sRGB copy.
#[test]
fn a_texture_two_materials_name_is_uploaded_once() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let (first, second) = (
        AssetUUID::new_v5("materials/first.kmat"),
        AssetUUID::new_v5("materials/second.kmat"),
    );
    studio.land_texture(paint, 2);
    for material in [first, second] {
        studio.land_material(material, coloured_with(paint));
        studio.name(material);
    }

    studio.settle();

    assert_eq!(studio.device.textures().len(), 1, "one upload for both");
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the texture's sRGB copy is stored");
    for material in [first, second] {
        let made = studio
            .gpu_material(material)
            .unwrap_or_else(|| panic!("the material {material:?} is made"));
        assert_eq!(
            made.base_color_view,
            Some(srgb.view),
            "the material {material:?} binds the shared sRGB copy's view"
        );
    }
}

/// **A texture one material names in two slots is uploaded once.**
#[test]
fn a_texture_one_material_names_in_two_slots_is_uploaded_once() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/glowing.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(
        material,
        StandardMaterial {
            base_color_texture: Some(paint),
            emissive_texture: Some(paint),
            ..Default::default()
        },
    );
    studio.name(material);

    studio.settle();

    assert_eq!(
        studio.device.textures().len(),
        1,
        "one upload for both slots"
    );
    let made = studio.gpu_material(material).expect("the material is made");
    assert!(made.base_color_view.is_some());
    assert_eq!(
        made.base_color_view, made.emissive_view,
        "both colour slots bind the one sRGB copy's view"
    );
}

/// **A texture read as colour and as data is a copy per form.**
///
/// One material reads it as its base colour and as its normal map. A view
/// shares its texture's mips, and one chain cannot be filtered right for both,
/// so each form is an upload of its own: the colour one in the sRGB format,
/// the normal one in the linear format, each slot binding its form's view.
#[test]
fn a_texture_read_as_colour_and_as_data_is_a_copy_per_form() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/both.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(
        material,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(paint),
            ..Default::default()
        },
    );
    studio.name(material);

    studio.settle();

    let textures = studio.device.textures();
    assert_eq!(textures.len(), 2, "an upload per form: {textures:?}");
    let made = studio.gpu_material(material).expect("the material is made");
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the sRGB copy is stored");
    let normal = studio
        .gpu_texture(paint, TextureForm::Normal)
        .expect("the normal copy is stored");
    assert_ne!(
        srgb.texture, normal.texture,
        "each form is an upload of its own"
    );
    assert_eq!(
        made.base_color_view,
        Some(srgb.view),
        "the colour slot binds the sRGB copy"
    );
    assert_eq!(
        made.normal_view,
        Some(normal.view),
        "the normal slot binds the normal copy"
    );
    let format_of = |copy: GpuTexture| {
        textures
            .iter()
            .find(|texture| texture.id == copy.texture)
            .map(|texture| texture.format)
    };
    assert_eq!(
        format_of(srgb),
        Some(TextureFormat::Rgba8UnormSrgb),
        "the colour form is uploaded as sRGB"
    );
    assert_eq!(
        format_of(normal),
        Some(TextureFormat::Rgba8Unorm),
        "the normal form is uploaded linear"
    );
    studio.assert_drawable(material, "settled");
}

/// **On a device without view formats, a colour slot binds the sRGB copy's own upload.**
///
/// Such a device cannot view the linear upload as sRGB: the sRGB form is an
/// upload of its own, and the material binds its view, as on any device.
#[test]
fn on_a_device_without_view_formats_a_colour_slot_binds_the_srgb_copys_own_upload() {
    let mut studio = Studio::on_device(RecordingDevice::without_view_formats());
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/both.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(
        material,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(paint),
            ..Default::default()
        },
    );
    studio.name(material);

    studio.settle();

    let made = studio.gpu_material(material).expect("the material is made");
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the sRGB copy is made");
    let normal = studio
        .gpu_texture(paint, TextureForm::Normal)
        .expect("the normal copy is made");
    assert_eq!(
        made.base_color_view,
        Some(srgb.view),
        "the base colour binds the sRGB copy"
    );
    assert_eq!(
        made.normal_view,
        Some(normal.view),
        "the normal map binds the normal copy"
    );
    assert_ne!(
        srgb.texture, normal.texture,
        "the sRGB copy is an upload of its own"
    );
    let textures = studio.device.textures();
    assert_eq!(textures.len(), 2, "one upload per form: {textures:?}");
    assert!(
        textures
            .iter()
            .all(|texture| texture.view_formats.is_empty()),
        "no view format is asked of the device: {textures:?}"
    );
    assert_eq!(
        studio.device.texture_of_view(srgb.view),
        Some(srgb.texture),
        "the sRGB view is of its own upload"
    );
    assert_eq!(
        textures
            .iter()
            .find(|texture| texture.id == srgb.texture)
            .map(|texture| texture.format),
        Some(TextureFormat::Rgba8UnormSrgb),
        "the sRGB copy is uploaded in the sRGB format"
    );
    studio.assert_drawable(material, "settled");
}

/// **On a device without view formats, a texture read only as colour keeps one upload resident.**
///
/// Its sRGB copy is an upload of its own, depending on nothing: no linear
/// copy is made for it, nor kept.
#[test]
fn on_a_device_without_view_formats_a_texture_read_only_as_colour_keeps_one_upload() {
    let mut studio = Studio::on_device(RecordingDevice::without_view_formats());
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    studio.name(material);

    studio.settle();

    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the sRGB copy is made");
    assert_eq!(
        studio.gpu_texture(paint, TextureForm::Linear),
        None,
        "no linear copy is resident"
    );
    let textures = studio.device.textures();
    assert_eq!(textures.len(), 1, "one upload: {textures:?}");
    assert_eq!(textures[0].id, srgb.texture, "the sRGB copy's own");
    assert_eq!(textures[0].format, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(
        studio
            .gpu_material(material)
            .and_then(|made| made.base_color_view),
        Some(srgb.view),
        "the base colour binds the sRGB copy"
    );
    studio.assert_drawable(material, "settled");
}

/// **On a device without view formats, a repainted texture is uploaded once per form.**
///
/// The material reads it as colour and as a normal map, so both forms are
/// wanted. Each is an upload of the source, not of the other form: one
/// landing gives the other nothing to upload again.
#[test]
fn on_a_device_without_view_formats_a_repainted_texture_is_uploaded_once_per_form() {
    let mut studio = Studio::on_device(RecordingDevice::without_view_formats());
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(
        material,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(paint),
            ..Default::default()
        },
    );
    studio.name(material);
    studio.settle();

    studio.land_texture(paint, 4);
    studio.settle();

    let repainted: Vec<TextureFormat> = studio
        .device
        .textures()
        .iter()
        .filter(|texture| texture.size.width == 4)
        .map(|texture| texture.format)
        .collect();
    assert_eq!(
        repainted.len(),
        2,
        "the repainted texture is uploaded once per form: {repainted:?}"
    );
    assert!(
        repainted.contains(&TextureFormat::Rgba8Unorm)
            && repainted.contains(&TextureFormat::Rgba8UnormSrgb),
        "once in each form's format: {repainted:?}"
    );
    studio.assert_drawable(material, "settled");
}

/// **On a device without view formats, a texture repainted in another format is uploaded in that format.**
///
/// The sRGB copy's own upload carries the new pixels, so it takes their
/// format, even while the linear copy it is filed with is still the old one.
#[test]
fn on_a_device_without_view_formats_a_texture_repainted_in_another_format_is_uploaded_in_it() {
    let mut studio = Studio::on_device(RecordingDevice::without_view_formats());
    let paint = AssetUUID::new_v5("textures/paint.tif");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    studio.name(material);
    studio.settle();
    let before = studio.device.textures().len();

    studio.store.store::<CpuTexture>().write_recovered().insert(
        paint,
        AssetHandle::new(CpuTexture {
            pixels: vec![0; 2 * 8],
            size: Extent3D {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba16Float,
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
        }),
    );
    studio.settle();

    let uploads = studio.device.textures().split_off(before);
    assert!(!uploads.is_empty(), "the premise: the repaint is uploaded");
    assert!(
        uploads
            .iter()
            .all(|upload| upload.format == TextureFormat::Rgba16Float),
        "an upload of the float pixels in another format: {uploads:?}"
    );
}

// --- Made off the frame ---------------------------------------------------

/// Plays engine frames until the material `uuid` lands, checking that no
/// frame makes anything on the device; returns the residency of each copy
/// filed meanwhile.
fn made_off_the_frame(studio: &mut Studio, uuid: AssetUUID) -> Vec<&'static str> {
    let mut filed = Vec::new();
    for _ in 0..MOST_TICKS {
        studio.intake();
        let before = studio.device.created_count();
        studio.frame();
        assert_eq!(
            studio.device.created_count(),
            before,
            "a frame makes nothing on the device"
        );
        filed.extend(studio.make_filed());
        studio.maintenance();
        if studio.gpu_material(uuid).is_some() {
            return filed;
        }
    }
    panic!("the material {uuid:?} lands, made off the frame");
}

/// **A material is made off the frame.**
///
/// The frames only file: no frame makes anything on the device. A material
/// waiting on its texture is made in the texture's pass, by the GPU's kind of
/// work; a material named once its texture is on the GPU is filed by its own
/// runner and made by that kind of work too. Each lands at a boundary.
#[test]
fn a_material_is_made_off_the_frame() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let (first, second) = (
        AssetUUID::new_v5("materials/painted.kmat"),
        AssetUUID::new_v5("materials/repainted.kmat"),
    );
    studio.land_texture(paint, 2);
    studio.land_material(first, coloured_with(paint));
    studio.name(first);

    let filed = made_off_the_frame(&mut studio, first);
    assert!(
        filed.contains(&TextureOnGpu::NAME),
        "the texture was filed: {filed:?}"
    );
    assert!(
        !filed.contains(&MaterialOnGpu::NAME),
        "the material waiting on it is made in its pass, not filed: {filed:?}"
    );

    studio.land_material(second, coloured_with(paint));
    studio.name(second);
    let filed = made_off_the_frame(&mut studio, second);
    assert_eq!(
        filed,
        vec![MaterialOnGpu::NAME],
        "a material named once its texture is on the GPU is filed by its runner"
    );
}

// --- Repainted textures ---------------------------------------------------

/// **A repainted texture is uploaded once per form, and remakes every material binding it.**
///
/// One material reads it as colour, the other as a normal map: each form is
/// uploaded once again, and both materials are made again, each on its form's
/// new upload.
#[test]
fn a_repainted_texture_is_uploaded_once_per_form_and_remakes_every_material_binding_it() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let (coloured, bumped) = (
        AssetUUID::new_v5("materials/coloured.kmat"),
        AssetUUID::new_v5("materials/bumped.kmat"),
    );
    studio.land_texture(paint, 2);
    studio.land_material(coloured, coloured_with(paint));
    studio.land_material(bumped, bumped_with(paint));
    studio.name(coloured);
    studio.name(bumped);
    studio.settle();
    let before = [coloured, bumped].map(|uuid| {
        studio
            .gpu_material(uuid)
            .unwrap_or_else(|| panic!("the premise: {uuid:?} is made"))
    });

    studio.land_texture(paint, 4);
    studio.settle();

    let repainted: Vec<TextureId> = studio
        .device
        .textures()
        .iter()
        .filter(|texture| texture.size.width == 4)
        .map(|texture| texture.id)
        .collect();
    assert_eq!(
        repainted.len(),
        2,
        "the repainted texture is uploaded once per form read"
    );
    let after = [coloured, bumped].map(|uuid| {
        studio
            .gpu_material(uuid)
            .unwrap_or_else(|| panic!("{uuid:?} is made again"))
    });
    assert_ne!(after[0].bind_group, before[0].bind_group, "made again");
    assert_ne!(after[1].bind_group, before[1].bind_group, "made again");
    for (view, form) in [
        (after[0].base_color_view, TextureForm::Srgb),
        (after[1].normal_view, TextureForm::Normal),
    ] {
        let view = view.expect("the material binds the texture");
        let copy = studio
            .gpu_texture(paint, form)
            .unwrap_or_else(|| panic!("the {form:?} copy is stored"));
        assert_eq!(view, copy.view, "the material binds its form's copy");
        assert!(
            repainted.contains(&copy.texture),
            "the {form:?} copy is of a repainted upload"
        );
    }
}

/// **A repainted texture never leaves a frame without its materials.**
///
/// From the repaint until the materials are made on the new texture, every
/// frame draws each material whole: its copy is stored, and nothing it binds
/// has been given back.
#[test]
fn a_repainted_texture_never_leaves_a_frame_without_its_materials() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let (coloured, bumped) = (
        AssetUUID::new_v5("materials/coloured.kmat"),
        AssetUUID::new_v5("materials/bumped.kmat"),
    );
    studio.land_texture(paint, 2);
    studio.land_material(coloured, coloured_with(paint));
    studio.land_material(bumped, bumped_with(paint));
    studio.name(coloured);
    studio.name(bumped);
    studio.settle();

    studio.land_texture(paint, 4);
    let mut remade = false;
    for frame in 0..MOST_TICKS {
        studio.intake();
        studio.frame();
        for uuid in [coloured, bumped] {
            studio.assert_drawable(uuid, &format!("frame {frame}"));
        }
        let filed = studio.make_filed();
        studio.maintenance();
        for uuid in [coloured, bumped] {
            studio.assert_drawable(uuid, &format!("after the maintenance of frame {frame}"));
        }
        let repainted = |form: TextureForm| {
            studio
                .gpu_texture(paint, form)
                .map(|copy| copy.texture)
                .filter(|texture| {
                    studio
                        .device
                        .textures()
                        .iter()
                        .any(|made| made.id == *texture && made.size.width == 4)
                })
        };
        let bound = [
            (
                studio
                    .gpu_material(coloured)
                    .and_then(|made| made.base_color_view),
                repainted(TextureForm::Srgb),
            ),
            (
                studio
                    .gpu_material(bumped)
                    .and_then(|made| made.normal_view),
                repainted(TextureForm::Normal),
            ),
        ];
        remade = bound.into_iter().all(|(view, texture)| {
            texture.is_some()
                && view.and_then(|view| studio.device.texture_of_view(view)) == texture
        });
        if remade && filed.is_empty() {
            break;
        }
    }
    assert!(remade, "the materials are made on the repainted texture");
    assert!(
        studio
            .device
            .textures()
            .iter()
            .any(|texture| texture.size.width == 4),
        "the premise: the repaint was uploaded"
    );
}

/// **The sRGB copy of a repainted texture stays until its material is made on the new one.**
///
/// The old copy's view and texture are kept while the material in the store
/// binds them, and given back at the first maintenance after the material is
/// made on the new copy.
#[test]
fn the_srgb_copy_of_a_repainted_texture_stays_until_its_material_is_remade_on_the_new_one() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    studio.name(material);
    studio.settle();
    let old = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the premise: the sRGB copy is stored");
    assert_eq!(
        studio
            .gpu_material(material)
            .and_then(|made| made.base_color_view),
        Some(old.view),
        "the premise: the material binds the sRGB copy's view"
    );

    studio.land_texture(paint, 4);
    let mut moved = false;
    for frame in 0..MOST_TICKS {
        studio.tick();
        let bound = studio
            .gpu_material(material)
            .and_then(|made| made.base_color_view);
        if bound != Some(old.view) {
            moved = true;
            break;
        }
        assert!(
            !studio.destroyed(Destroyed::View(old.view)),
            "frame {frame}: the old sRGB view is given back while the material binds it"
        );
        assert!(
            !studio.destroyed(Destroyed::Texture(old.texture)),
            "frame {frame}: the old texture is given back while its view is bound"
        );
    }
    assert!(moved, "the material is made on the new sRGB copy");

    studio.maintenance();
    assert!(
        studio.destroyed(Destroyed::View(old.view)),
        "the old sRGB view goes once nothing is made with it"
    );
    assert!(
        studio.destroyed(Destroyed::Texture(old.texture)),
        "the old texture goes with its view"
    );
}

// --- Release and eviction -------------------------------------------------

/// **A material's release gives back its bind group and its buffer, not its textures.**
///
/// The views it binds are its textures' shared copies, released by them.
#[test]
fn a_material_release_frees_its_bind_group_and_buffer_not_its_textures() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/both.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(
        material,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(paint),
            ..Default::default()
        },
    );
    studio.name(material);
    studio.settle();
    let made = studio.gpu_material(material).expect("the premise: made");
    let mut projector =
        MaterialOnGpu::target(&studio.runtime).expect("the runtime holds the whole target");
    let before = studio.device.destroyed().len();

    MaterialOnGpu::release(&made, &mut projector);

    assert_eq!(
        studio.device.destroyed().split_off(before),
        vec![
            Destroyed::BindGroup(made.bind_group),
            Destroyed::Buffer(made.uniform_buffer)
        ],
        "the release gives back the bind group and the buffer alone: the views are the textures' copies"
    );
}

/// **A texture no material names any more is evicted after its materials.**
///
/// Nothing names the material: the maintenance gives back the material,
/// then the texture's copies it bound.
#[test]
fn a_texture_no_material_names_any_more_is_evicted_after_its_materials() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    let entity = studio.name(material);
    studio.settle();
    let made = studio.gpu_material(material).expect("the premise: made");
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the premise: the sRGB copy is stored");

    studio.world.despawn(entity);
    studio.maintenance();
    studio.maintenance();

    assert!(
        studio.gpu_material(material).is_none(),
        "the material is evicted"
    );
    assert!(
        studio.gpu_texture(paint, TextureForm::Srgb).is_none()
            && studio.gpu_texture(paint, TextureForm::Linear).is_none(),
        "the texture's copies are evicted"
    );
    let destroyed = studio.device.destroyed();
    let at = |what: Destroyed| {
        destroyed
            .iter()
            .position(|done| *done == what)
            .unwrap_or_else(|| panic!("{what:?} is given back: {destroyed:?}"))
    };
    let material_at = at(Destroyed::BindGroup(made.bind_group));
    assert!(
        material_at < at(Destroyed::View(srgb.view)),
        "the material goes before the view it binds"
    );
    assert!(
        material_at < at(Destroyed::Texture(srgb.texture)),
        "the material goes before the texture it binds"
    );
}

/// **A texture gone takes its materials off until it lands again.**
///
/// The material does not change: it waits for its texture, with no
/// fallback, and is made again once the texture lands again.
#[test]
fn a_texture_gone_takes_its_materials_off_until_it_lands_again() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    studio.name(material);
    studio.settle();
    let first = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the premise: the texture's copy is stored");

    studio.remove_texture(paint);
    studio.ticks(2);
    assert!(
        studio.gpu_material(material).is_none(),
        "a material whose texture is gone is not drawn"
    );
    assert!(
        studio.gpu_texture(paint, TextureForm::Srgb).is_none()
            && studio.gpu_texture(paint, TextureForm::Linear).is_none(),
        "the texture's copies are taken off"
    );
    assert!(
        studio.destroyed(Destroyed::Texture(first.texture)),
        "the copy taken off gives its texture back"
    );

    studio.land_texture(paint, 2);
    studio.settle();
    assert!(
        studio.gpu_material(material).is_some(),
        "the material is made again once its texture lands again"
    );
}

// --- A refused build ------------------------------------------------------

/// **A refused material build gives back its buffer and keeps the textures.**
///
/// Every layout is refused: each try gives back the uniform buffer it made,
/// while the texture's copy, uploaded once, stays for the next try.
#[test]
fn a_refused_material_build_gives_back_its_buffer_and_keeps_the_textures() {
    let mut studio = Studio::with_pipelines(Arc::new(RefusingLayouts));
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    studio.name(material);

    studio.ticks(8);

    assert!(
        studio.gpu_material(material).is_none(),
        "the premise: a refused build stores no copy"
    );
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the texture's copy stays for the next try");
    assert_eq!(
        studio.device.textures().len(),
        1,
        "the texture is uploaded once, whatever the tries"
    );
    assert_eq!(
        studio.device.destroyed_buffers().len(),
        studio.device.buffers_with_data().len(),
        "every uniform buffer a refused build made is given back"
    );
    assert!(
        !studio.destroyed(Destroyed::View(srgb.view))
            && studio.device.destroyed_textures().is_empty(),
        "a refused build gives back none of its textures' copies"
    );
}

/// **A refused build leaves alone the textures another material binds.**
///
/// Two materials read one texture; the one with a normal map is refused. The
/// other is made, binding the shared copy's view, and no texture copy is
/// given back.
#[test]
fn a_refused_build_leaves_alone_the_textures_another_material_binds() {
    let mut studio = Studio::with_pipelines(Arc::new(RefusingNormalMaps));
    let paint = AssetUUID::new_v5("textures/paint.png");
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let (plain, bumpy) = (
        AssetUUID::new_v5("materials/plain.kmat"),
        AssetUUID::new_v5("materials/bumpy.kmat"),
    );
    studio.land_texture(paint, 1);
    studio.land_texture(bumps, 2);
    studio.land_material(plain, coloured_with(paint));
    studio.land_material(
        bumpy,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(bumps),
            ..Default::default()
        },
    );
    studio.name(plain);
    studio.name(bumpy);

    studio.ticks(8);

    assert!(studio.gpu_material(bumpy).is_none(), "the premise: refused");
    let made = studio
        .gpu_material(plain)
        .expect("the material made beside the refused one is stored");
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the shared texture's copy is stored");
    assert_eq!(
        made.base_color_view,
        Some(srgb.view),
        "it binds the shared copy's view"
    );
    assert!(
        !studio.destroyed(Destroyed::View(srgb.view))
            && studio.device.destroyed_textures().is_empty(),
        "the refused build gives back none of the textures' copies"
    );
}

// --- The shared sampler ---------------------------------------------------

/// **A material is made only once the shared samplers are installed, and binds them.**
///
/// Without the samplers the GPU's reach is not whole, and the frame has no
/// target either: nothing is made. Once they are installed, the material is
/// made, bound to the shared sampler.
#[test]
fn a_material_is_made_once_the_shared_samplers_are_installed() {
    let mut studio = Studio::new();
    let material = AssetUUID::new_v5("materials/plain.kmat");
    studio.land_material(material, StandardMaterial::default());
    studio.name(material);
    studio.runtime.resources.remove::<SharedSamplers>();

    studio.ticks(3);
    assert!(
        studio.gpu_material(material).is_none(),
        "a material with no sampler has no GPU copy"
    );
    assert!(
        studio.device.bind_groups().is_empty() && studio.device.buffers_with_data().is_empty(),
        "nothing is made without the sampler"
    );

    studio.runtime.resources.insert(studio.samplers);
    studio.settle();
    let made = studio
        .gpu_material(material)
        .expect("the material is made once the samplers are installed");
    assert_eq!(
        made.sampler, studio.samplers.linear_repeat,
        "the material binds the shared sampler"
    );
}

// --- Copies replaced ------------------------------------------------------

/// **A replaced material keeps its old copy until its new one lands, then releases it.**
///
/// The old copy is drawn until the new one is stored, and given back at the
/// next maintenance, after the render.
#[test]
fn a_replaced_material_releases_its_old_copy_once_the_new_one_lands() {
    let mut studio = Studio::new();
    let material = AssetUUID::new_v5("materials/plain.kmat");
    let rough = |roughness: f32| StandardMaterial {
        roughness,
        ..Default::default()
    };
    studio.land_material(material, rough(0.5));
    studio.name(material);
    studio.settle();
    let first = studio.gpu_material(material).expect("the premise: made");

    studio.land_material(material, rough(0.9));
    for frame in 0..MOST_TICKS {
        studio.tick();
        let held = studio
            .gpu_material(material)
            .expect("a copy is always held");
        if held.bind_group != first.bind_group {
            break;
        }
        assert!(
            !studio.destroyed(Destroyed::BindGroup(first.bind_group)),
            "frame {frame}: the copy held is given back"
        );
    }
    studio.maintenance();

    let second = studio.gpu_material(material).expect("the new copy is held");
    assert_ne!(second.bind_group, first.bind_group, "made again");
    assert!(
        studio.destroyed(Destroyed::BindGroup(first.bind_group))
            && studio.destroyed(Destroyed::Buffer(first.uniform_buffer)),
        "the old copy is given back once the new one is held"
    );
}

// --- A resync ---------------------------------------------------------------

/// **A resync lets go of a material gone from both stores.**
///
/// The material was named and made, then its entity went and the eviction
/// freed its GPU copy, then its copy left the store in a run of more
/// arrivals than the journal keeps. After the resync, nothing the residency
/// remembers holds it.
#[test]
fn a_resync_lets_go_of_a_material_gone_from_both_stores() {
    let mut studio = Studio::new();
    let counted = AssetUUID::new_v5("materials/counted.kmat");
    let busy = AssetUUID::new_v5("materials/busy.kmat");
    let alive = Arc::new(());
    studio.land_material(
        counted,
        Counted {
            _alive: Arc::clone(&alive),
        },
    );
    let entity = studio.name(counted);
    studio.settle();
    assert!(studio.gpu_material(counted).is_some(), "the premise: made");

    studio.world.despawn(entity);
    studio.maintenance();
    {
        let materials = studio.store.store::<Box<dyn Material>>();
        let mut materials = materials.write_recovered();
        materials.remove(&counted);
        for _ in 0..=ARRIVALS_KEPT {
            materials.insert(
                busy,
                AssetHandle::new(Box::new(StandardMaterial::default()) as Box<dyn Material>),
            );
        }
    }
    studio.ticks(3);

    assert_eq!(
        Arc::strong_count(&alive),
        1,
        "nothing the residency remembers holds the material gone from both stores"
    );
}

// --- The eviction ---------------------------------------------------------

/// **A material the eviction freed holds no texture copy.**
///
/// Nothing names it, so the eviction frees its GPU copy; the texture's GPU
/// copies, which only it bound, go too.
#[test]
fn a_material_the_eviction_freed_holds_no_texture_copy() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    studio.land_texture(paint, 2);
    studio.land_material(material, coloured_with(paint));
    let entity = studio.name(material);
    studio.settle();
    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the premise: the texture's copy is stored");

    studio.world.despawn(entity);
    studio.ticks(2);

    assert!(
        studio.gpu_material(material).is_none(),
        "the premise: its GPU copy is freed"
    );
    assert!(
        studio.gpu_texture(paint, TextureForm::Srgb).is_none()
            && studio.gpu_texture(paint, TextureForm::Linear).is_none(),
        "no GPU copy of its texture is kept for it"
    );
    assert!(studio.destroyed(Destroyed::Texture(srgb.texture)));
}

// --- Chained in their texture's pass ----------------------------------------

/// Lands `value` under `material`, names it, and plays frames until it waits
/// for its textures, none of which has landed.
fn waiting_for_its_textures(studio: &mut Studio, material: AssetUUID, value: StandardMaterial) {
    studio.land_material(material, value);
    studio.name(material);
    studio.settle();
    assert!(
        studio.gpu_material(material).is_none(),
        "the premise: the material waits for its textures"
    );
}

/// **A material waiting on its texture is made in the pass its texture is made.**
///
/// The texture lands, and the next frame files it alone. Its pass makes the
/// material waiting on it too, so the boundary after it lands both: one
/// frame from the texture's arrival to its material drawn.
#[test]
fn a_material_waiting_on_its_texture_is_made_in_the_pass_its_texture_is_made() {
    let mut studio = Studio::new();
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let material = AssetUUID::new_v5("materials/bumped.kmat");
    waiting_for_its_textures(&mut studio, material, bumped_with(bumps));

    studio.land_texture(bumps, 2);
    let filed = studio.tick();
    assert_eq!(
        filed,
        vec![TextureOnGpu::NAME],
        "the premise: the frame files the texture alone"
    );
    studio.intake();

    let normal = studio
        .gpu_texture(bumps, TextureForm::Normal)
        .expect("the texture lands at the boundary after its pass");
    let made = studio
        .gpu_material(material)
        .expect("the material lands at the same boundary, made in its texture's pass");
    assert_eq!(
        made.normal_view,
        Some(normal.view),
        "the material binds the texture made in its pass"
    );
    studio.assert_drawable(material, "at the boundary");
}

/// **A chained dependent lands after its dependency, at the same boundary.**
///
/// The material is chained on the texture's sRGB copy, made in its pass. At
/// the boundary each lands after what it is made on, so each lands current:
/// none is retired, and the next frame makes nothing again.
#[test]
fn a_chained_dependent_lands_after_its_dependency_at_the_same_boundary() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    waiting_for_its_textures(&mut studio, material, coloured_with(paint));

    studio.land_texture(paint, 2);
    studio.tick();
    studio.intake();

    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the sRGB copy lands at the boundary after its pass");
    let made = studio
        .gpu_material(material)
        .expect("the material lands at the same boundary");
    assert_eq!(made.base_color_view, Some(srgb.view));
    assert_eq!(
        (
            studio.retired::<TextureOnGpu>(),
            studio.retired::<MaterialOnGpu>()
        ),
        (0, 0),
        "each copy landed after what it is made on: none is retired"
    );
    studio.frame();
    assert_eq!(
        studio.make_filed(),
        Vec::<&str>::new(),
        "each copy landed current: the next frame makes nothing again"
    );
}

/// **A material reading two forms of a texture is made once, on both.**
///
/// It reads one texture as colour and as a normal map: two copies, each an
/// upload of its own. Once both have landed the material is made once,
/// binding each form's view, and no make of it is thrown away.
#[test]
fn a_material_reading_two_forms_of_a_texture_is_made_once_on_both() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/both.kmat");
    waiting_for_its_textures(
        &mut studio,
        material,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(paint),
            ..Default::default()
        },
    );

    studio.land_texture(paint, 2);
    studio.settle();

    let made = studio
        .gpu_material(material)
        .expect("the material is made once both forms have landed");
    let (srgb, normal) = (
        studio
            .gpu_texture(paint, TextureForm::Srgb)
            .expect("the sRGB copy lands"),
        studio
            .gpu_texture(paint, TextureForm::Normal)
            .expect("the normal copy lands"),
    );
    assert_eq!(made.base_color_view, Some(srgb.view));
    assert_eq!(made.normal_view, Some(normal.view));
    let made_groups = studio.material_bind_groups();
    assert_eq!(
        made_groups.len(),
        1,
        "the material is made once: {made_groups:?}"
    );
    assert_eq!(
        studio.retired::<MaterialOnGpu>(),
        0,
        "no make of the material was retired"
    );
}

/// **A dependent with another dependency not current is not chained.**
///
/// Two textures land together and are filed in a pass each. The material
/// reading only the first is chained in its pass. The one reading both is
/// chained in neither: each pass makes one texture while the other is not in
/// the store. Its runner makes it once both have landed.
#[test]
fn a_dependent_with_another_dependency_not_current_is_not_chained() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let (plain, both) = (
        AssetUUID::new_v5("materials/plain.kmat"),
        AssetUUID::new_v5("materials/both.kmat"),
    );
    studio.land_material(plain, coloured_with(paint));
    studio.land_material(
        both,
        StandardMaterial {
            base_color_texture: Some(paint),
            normal_map: Some(bumps),
            ..Default::default()
        },
    );
    studio.name(plain);
    studio.name(both);
    studio.settle();

    studio.land_texture(paint, 2);
    studio.land_texture(bumps, 4);
    let filed = studio.tick();
    assert_eq!(
        filed,
        vec![TextureOnGpu::NAME; 2],
        "the premise: each texture is filed in a pass of its own"
    );
    studio.intake();

    assert!(
        studio.gpu_material(plain).is_some(),
        "the material reading only the first texture is chained in its pass"
    );
    assert!(
        studio.gpu_material(both).is_none(),
        "the material reading both is chained in neither pass"
    );
    studio.settle();
    assert!(
        studio.gpu_material(both).is_some(),
        "its runner makes it once both textures have landed"
    );
}

/// **A chained dependent made on a ticket reads the pending copy.**
///
/// The texture is repainted. While its pass runs, the store still holds the
/// old upload; the material chained in that pass binds the new upload, made
/// in the pass and not landed yet, never the old one the store holds.
#[test]
fn a_chained_dependent_made_on_a_ticket_reads_the_pending_copy() {
    let mut studio = Studio::new();
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let material = AssetUUID::new_v5("materials/bumped.kmat");
    studio.land_texture(bumps, 2);
    studio.land_material(material, bumped_with(bumps));
    studio.name(material);
    studio.settle();
    let old = studio
        .gpu_texture(bumps, TextureForm::Normal)
        .expect("the premise: the upload is stored");

    studio.land_texture(bumps, 4);
    let before = studio.material_bind_groups().len();
    studio.tick();
    assert_eq!(
        studio.gpu_texture(bumps, TextureForm::Normal),
        Some(old),
        "the premise: before the boundary, the store holds the old upload"
    );
    let repainted = studio.uploaded_of_width(4);
    let new_views: Vec<TextureViewId> = studio
        .device
        .views()
        .iter()
        .filter(|view| view.texture == repainted)
        .map(|view| view.view)
        .collect();
    let made_in_pass = studio.material_bind_groups().split_off(before);
    assert_eq!(
        made_in_pass.len(),
        1,
        "the material is made in the repaint's pass"
    );
    assert!(
        made_in_pass[0]
            .iter()
            .any(|entry| entry.view.is_some_and(|view| new_views.contains(&view))),
        "the material made in the pass binds the upload made in it: {made_in_pass:?}"
    );
    assert!(
        made_in_pass[0]
            .iter()
            .all(|entry| entry.view != Some(old.view)),
        "the material made in the pass binds none of the old upload"
    );

    studio.intake();
    let normal = studio
        .gpu_texture(bumps, TextureForm::Normal)
        .expect("the new upload lands");
    assert_eq!(
        studio
            .gpu_material(material)
            .and_then(|made| made.normal_view),
        Some(normal.view),
        "the material landed binds the upload landed with it"
    );
}

/// **A repainted texture and its materials swap at one boundary.**
///
/// The repaint is filed in the frame after it lands, once per form read; at
/// the next boundary the new sRGB and normal copies and both materials made
/// on them land together. Until then every frame draws the old ones whole.
#[test]
fn a_repainted_texture_and_its_materials_swap_at_one_boundary() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let (coloured, bumped) = (
        AssetUUID::new_v5("materials/coloured.kmat"),
        AssetUUID::new_v5("materials/bumped.kmat"),
    );
    studio.land_texture(paint, 2);
    studio.land_material(coloured, coloured_with(paint));
    studio.land_material(bumped, bumped_with(paint));
    studio.name(coloured);
    studio.name(bumped);
    studio.settle();
    let old = [coloured, bumped].map(|uuid| {
        studio
            .gpu_material(uuid)
            .unwrap_or_else(|| panic!("the premise: {uuid:?} is made"))
    });

    studio.land_texture(paint, 4);
    studio.intake();
    studio.frame();
    let filed = studio.make_filed();
    assert!(
        !filed.is_empty() && filed.iter().all(|name| *name == TextureOnGpu::NAME),
        "the premise: the frame after the repaint files the texture alone: {filed:?}"
    );
    studio.maintenance();
    for (uuid, old) in [coloured, bumped].into_iter().zip(&old) {
        studio.assert_drawable(uuid, "before the boundary");
        assert_eq!(
            studio.gpu_material(uuid).map(|made| made.bind_group),
            Some(old.bind_group),
            "before the boundary, the old material is drawn"
        );
    }

    studio.intake();
    let repainted: Vec<TextureId> = studio
        .device
        .textures()
        .iter()
        .filter(|texture| texture.size.width == 4)
        .map(|texture| texture.id)
        .collect();
    let (srgb, normal) = (
        studio
            .gpu_texture(paint, TextureForm::Srgb)
            .expect("the sRGB copy is stored"),
        studio
            .gpu_texture(paint, TextureForm::Normal)
            .expect("the normal copy is stored"),
    );
    assert!(
        repainted.contains(&srgb.texture) && repainted.contains(&normal.texture),
        "at the boundary, both forms are of the repainted texture: {repainted:?}"
    );
    assert_eq!(
        studio
            .gpu_material(coloured)
            .and_then(|made| made.base_color_view),
        Some(srgb.view),
        "at the same boundary, the colour material binds the new sRGB copy"
    );
    assert_eq!(
        studio
            .gpu_material(bumped)
            .and_then(|made| made.normal_view),
        Some(normal.view),
        "at the same boundary, the normal-mapped material binds the new normal copy"
    );
    for uuid in [coloured, bumped] {
        studio.assert_drawable(uuid, "at the boundary");
    }
}

/// **A pass whose lease breaks retires its chain.**
///
/// The texture is repainted again after its pass was made: the pass's lease
/// breaks, so neither the sRGB copy nor the material chained on it lands.
/// Each is retired, and the material is asked again and made on the newest
/// texture.
#[test]
fn a_pass_whose_lease_breaks_retires_its_chain() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    waiting_for_its_textures(&mut studio, material, coloured_with(paint));

    studio.land_texture(paint, 2);
    studio.intake();
    studio.frame();
    let (staging, filed) = studio.stage_filed();
    assert_eq!(
        filed,
        vec![TextureOnGpu::NAME],
        "the premise: the frame files the upload alone"
    );
    studio.land_texture(paint, 4);
    studio.reserve.receive(staging);
    studio.intake();

    assert!(
        studio.gpu_texture(paint, TextureForm::Linear).is_none()
            && studio.gpu_texture(paint, TextureForm::Srgb).is_none(),
        "no copy of the texture made from the replaced pixels lands"
    );
    assert!(
        studio.gpu_material(material).is_none(),
        "the material chained on them does not land"
    );
    assert_eq!(
        studio.retired::<MaterialOnGpu>(),
        1,
        "the material made in the pass is retired"
    );
    assert_eq!(
        studio.retired::<TextureOnGpu>(),
        1,
        "the sRGB copy made in the pass is retired"
    );

    studio.maintenance();
    studio.settle();
    let made = studio
        .gpu_material(material)
        .expect("the material is asked again, and made");
    assert_eq!(
        made.base_color_view
            .and_then(|view| studio.device.texture_of_view(view)),
        Some(studio.uploaded_of_width(4)),
        "the material is made on the newest texture"
    );
}

/// **The runner keeps a chained copy in flight while its dependency has not landed.**
///
/// Between the pass and its boundary, a second entity names the material, so
/// its runner reads it again and finds no texture copy in the store yet. The
/// material chained in the pass still lands at the boundary.
#[test]
fn the_runner_keeps_a_chained_copy_in_flight_while_its_dependency_has_not_landed() {
    let mut studio = Studio::new();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let material = AssetUUID::new_v5("materials/painted.kmat");
    waiting_for_its_textures(&mut studio, material, coloured_with(paint));

    studio.land_texture(paint, 2);
    studio.tick();
    studio.name(material);
    studio.frame();
    studio.intake();

    let srgb = studio
        .gpu_texture(paint, TextureForm::Srgb)
        .expect("the sRGB copy lands at the boundary");
    let made = studio.gpu_material(material).expect(
        "the material chained in the pass lands, though its runner ran before the boundary",
    );
    assert_eq!(made.base_color_view, Some(srgb.view));
}

/// **A material changed while its texture is repainted lands once, on the new texture.**
///
/// The material's value changes in the frame its texture is repainted: its
/// runner files it on the upload held, and the repaint's pass chains it on the
/// new one. At the boundary the copy on the new upload is the one stored, and
/// once the frames settle only that copy's bind group is still live.
#[test]
fn a_material_changed_while_its_texture_is_repainted_lands_once_on_the_new_texture() {
    let mut studio = Studio::new();
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let material = AssetUUID::new_v5("materials/bumped.kmat");
    studio.land_texture(bumps, 2);
    studio.land_material(material, bumped_with(bumps));
    studio.name(material);
    studio.settle();

    studio.land_texture(bumps, 4);
    studio.land_material(
        material,
        StandardMaterial {
            normal_map: Some(bumps),
            metallic: 0.5,
            ..Default::default()
        },
    );
    studio.tick();
    studio.intake();

    let normal = studio
        .gpu_texture(bumps, TextureForm::Normal)
        .expect("the new upload lands");
    assert_eq!(
        studio
            .gpu_material(material)
            .and_then(|made| made.normal_view),
        Some(normal.view),
        "at the boundary after the repaint's pass, the changed material binds the new upload"
    );
    studio.assert_drawable(material, "at the boundary");
    studio.maintenance();
    studio.settle();
    studio.maintenance();
    let made = studio.gpu_material(material).expect("the material stays");
    let destroyed = studio.device.destroyed_bind_groups();
    let live: Vec<_> = studio
        .device
        .created_bind_groups()
        .into_iter()
        .filter(|group| group.layout == MATERIAL_LAYOUT && !destroyed.contains(&group.id))
        .map(|group| group.id)
        .collect();
    assert_eq!(
        live,
        vec![made.bind_group],
        "only the stored material's bind group is live"
    );
    studio.assert_drawable(material, "once settled");
}

/// **A material first named while its texture is repainted lands with the repaint.**
///
/// The texture is held and its repaint in flight when a material reading it
/// is landed and named. The material lands at the boundary the new upload
/// lands at, bound to it, and no make of it is thrown away.
#[test]
fn a_material_first_named_while_its_texture_is_repainted_lands_with_the_repaint() {
    let mut studio = Studio::new();
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let (first, second) = (
        AssetUUID::new_v5("materials/first.kmat"),
        AssetUUID::new_v5("materials/second.kmat"),
    );
    studio.land_texture(bumps, 2);
    studio.land_material(first, bumped_with(bumps));
    studio.name(first);
    studio.settle();

    studio.land_texture(bumps, 4);
    studio.land_material(second, bumped_with(bumps));
    studio.name(second);
    studio.tick();
    studio.intake();

    let normal = studio
        .gpu_texture(bumps, TextureForm::Normal)
        .expect("the new upload lands");
    assert_eq!(
        studio
            .gpu_material(second)
            .and_then(|made| made.normal_view),
        Some(normal.view),
        "the new material lands at the repaint's boundary, on the new upload"
    );
    assert_eq!(
        studio.retired::<MaterialOnGpu>(),
        0,
        "no make of the new material is thrown away"
    );
}
