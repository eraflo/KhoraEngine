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

//! The material residency's runs: the sampler, refused builds, replaced
//! copies, a resync and the eviction.

use khora_core::asset::{AssetUUID, StandardMaterial};
use khora_core::renderer::api::material::bindings::flag;
use khora_core::renderer::api::pipeline::LayoutKey;
use khora_core::renderer::api::resource::{
    SampleCount, TextureDimension, TextureFormat, TextureUsage,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::error::RenderError;

use super::*;
use crate::gpu::tests::device::{LayoutOnlyPipelines, RecordingDevice};

/// A decoded 8-bit RGBA texture of `width` × `height`, as the image
/// decoder hands it over (the material slot picks its colour space).
fn rgba8_texture(width: u32, height: u32) -> AssetHandle<CpuTexture> {
    AssetHandle::new(CpuTexture {
        pixels: vec![255; (width * height * 4) as usize],
        size: khora_core::math::Extent3D {
            width,
            height,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
    })
}

/// A runtime holding `store` and `device`, where the eviction reaches them.
fn maintenance_runtime(store: &AssetStore, device: &Arc<RecordingDevice>) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.resources.insert(store.clone());
    runtime
        .backends
        .insert(Arc::clone(device) as Arc<dyn GraphicsDevice>);
    runtime
}

// --- The shared sampler ------------------------------------------------

/// **A device refusing the material sampler uploads no material and panics nowhere.**
///
/// The store holds a plain material an entity names; the device refuses
/// the sampler every material binds. The sync uploads nothing and makes no
/// GPU copy. Once the device accepts, the next sync creates the sampler and
/// makes the GPU copy under the material's uuid, bound to it.
#[test]
fn a_refused_material_sampler_uploads_nothing_until_the_device_accepts() {
    let store = AssetStore::new();
    let projection = ProjectionRegistry::new(store.clone());
    let device = RecordingDevice::default();
    device.refuse_samplers(true);
    let uuid = AssetUUID::new_v5("materials/plain.kmat");
    store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the material store")
        .insert(
            uuid,
            AssetHandle::new(Box::new(StandardMaterial::default()) as Box<dyn Material>),
        );
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid));
    let resident = |store: &AssetStore| {
        store
            .store::<GpuMaterial>()
            .read()
            .expect("the gpu material store")
            .get(&uuid)
            .cloned()
    };

    projection.sync_materials(&world, Tick(0), &device, &LayoutOnlyPipelines, None);
    assert!(
        resident(&store).is_none(),
        "a material with no sampler has no GPU copy"
    );
    assert!(
        device.buffers_with_data().is_empty() && device.bind_groups().is_empty(),
        "nothing is uploaded without the sampler"
    );

    device.refuse_samplers(false);
    projection.sync_materials(&world, Tick(0), &device, &LayoutOnlyPipelines, None);
    let Some(made) = resident(&store) else {
        panic!("the material is uploaded once the device accepts its sampler");
    };
    assert_eq!(
        device.samplers(),
        vec![made.sampler],
        "the sampler is created once the device accepts it, and the material binds it"
    );
}

// --- A refused build -----------------------------------------------------

/// A pipeline system that refuses every material layout.
struct RefusingLayouts;

impl PipelineSystem for RefusingLayouts {
    fn layout(
        &self,
        _device: &dyn GraphicsDevice,
        _key: LayoutKey,
        _variant: &ShaderVariantKey,
    ) -> Result<khora_core::renderer::api::command::BindGroupLayoutId, RenderError> {
        Err(RenderError::Internal("no material layout".into()))
    }
    fn inline_layout(
        &self,
        _device: &dyn GraphicsDevice,
        _label: &'static str,
        _entries: &[khora_core::renderer::api::command::BindGroupLayoutEntry],
    ) -> Result<khora_core::renderer::api::command::BindGroupLayoutId, RenderError> {
        unreachable!("the material projection builds no inline layout")
    }
    fn pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &khora_core::renderer::api::pipeline::PipelineSpec,
    ) -> Result<khora_core::renderer::api::pipeline::RenderPipelineId, RenderError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &khora_core::renderer::api::pipeline::ComputePipelineSpec,
    ) -> Result<khora_core::renderer::api::pipeline::ComputePipelineId, RenderError> {
        unreachable!("the material projection builds no pipeline")
    }
}

/// **A material whose build is refused gives back what it made.**
///
/// Its texture and uniform buffer are made before the layout is refused;
/// no GPU copy holds them, so the device gets them back, on every retry.
#[test]
fn a_refused_material_build_gives_back_what_it_made() {
    let store = AssetStore::new();
    let projection = ProjectionRegistry::new(store.clone());
    let device = RecordingDevice::default();
    let uuid = AssetUUID::new_v5("materials/painted.kmat");
    let paint = AssetUUID::new_v5("textures/paint.png");
    store
        .store::<CpuTexture>()
        .write()
        .expect("the texture store")
        .insert(paint, rgba8_texture(1, 1));
    store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the material store")
        .insert(
            uuid,
            AssetHandle::new(Box::new(StandardMaterial {
                base_color_texture: Some(paint),
                ..Default::default()
            }) as Box<dyn Material>),
        );
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid));

    for _ in 0..2 {
        projection.sync_materials(&world, Tick(0), &device, &RefusingLayouts, None);
    }

    assert_eq!(
        device.textures().len(),
        2,
        "the premise: each of the two tries made the material's texture"
    );
    assert!(
        store
            .store::<GpuMaterial>()
            .read()
            .expect("the gpu material store")
            .get(&uuid)
            .is_none(),
        "the premise: a refused build makes no GPU copy"
    );
    assert_eq!(
        device.destroyed_textures().len(),
        device.textures().len(),
        "every texture a refused build made is given back"
    );
    assert_eq!(
        device.destroyed_buffers().len(),
        device.buffers_with_data().len(),
        "every uniform buffer a refused build made is given back"
    );
}

/// A pipeline system that refuses the layout of a material with a normal map.
struct RefusingNormalMaps;

impl PipelineSystem for RefusingNormalMaps {
    fn layout(
        &self,
        device: &dyn GraphicsDevice,
        key: LayoutKey,
        variant: &ShaderVariantKey,
    ) -> Result<khora_core::renderer::api::command::BindGroupLayoutId, RenderError> {
        if variant.has_flag(flag::HAS_NORMAL_MAP) {
            return Err(RenderError::Internal("no normal-mapped layout".into()));
        }
        LayoutOnlyPipelines.layout(device, key, variant)
    }
    fn inline_layout(
        &self,
        _device: &dyn GraphicsDevice,
        _label: &'static str,
        _entries: &[khora_core::renderer::api::command::BindGroupLayoutEntry],
    ) -> Result<khora_core::renderer::api::command::BindGroupLayoutId, RenderError> {
        unreachable!("the material projection builds no inline layout")
    }
    fn pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &khora_core::renderer::api::pipeline::PipelineSpec,
    ) -> Result<khora_core::renderer::api::pipeline::RenderPipelineId, RenderError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &khora_core::renderer::api::pipeline::ComputePipelineSpec,
    ) -> Result<khora_core::renderer::api::pipeline::ComputePipelineId, RenderError> {
        unreachable!("the material projection builds no pipeline")
    }
}

/// **A refused build gives back only what it made, not a texture another material binds.**
///
/// Two materials name one texture and are built in one run; the one with
/// a normal map is refused. The other stays resident with its texture.
#[test]
fn a_refused_build_leaves_alone_the_texture_another_material_binds() {
    let store = AssetStore::new();
    let projection = ProjectionRegistry::new(store.clone());
    let device = RecordingDevice::default();
    let paint = AssetUUID::new_v5("textures/paint.png");
    let bumps = AssetUUID::new_v5("textures/bumps.png");
    let plain = AssetUUID::new_v5("materials/plain.kmat");
    let bumpy = AssetUUID::new_v5("materials/bumpy.kmat");
    {
        let textures = store.store::<CpuTexture>();
        let mut textures = textures.write().expect("the texture store");
        textures.insert(paint, rgba8_texture(1, 1));
        textures.insert(bumps, rgba8_texture(2, 1));
    }
    {
        let materials = store.store::<Box<dyn Material>>();
        let mut materials = materials.write().expect("the material store");
        for (uuid, normal_map) in [(plain, None), (bumpy, Some(bumps))] {
            materials.insert(
                uuid,
                AssetHandle::new(Box::new(StandardMaterial {
                    base_color_texture: Some(paint),
                    normal_map,
                    ..Default::default()
                }) as Box<dyn Material>),
            );
        }
    }
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(plain));
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(bumpy));

    projection.sync_materials(&world, Tick(0), &device, &RefusingNormalMaps, None);

    let gpu = store.store::<GpuMaterial>();
    let gpu = gpu.read().expect("the gpu material store");
    assert!(gpu.get(&bumpy).is_none(), "the premise: refused");
    let Some(resident) = gpu.get(&plain) else {
        panic!("the material built beside the refused one is resident");
    };
    let destroyed = device.destroyed_textures();
    let Some(texture) = resident.base_color_texture else {
        panic!("the resident material owns its base colour texture");
    };
    assert!(
        !destroyed.contains(&texture),
        "the resident material's texture is not given back: {destroyed:?}"
    );
    assert_eq!(
        destroyed.len(),
        2,
        "the refused build gives back its own two textures"
    );
}

// --- Copies replaced ---------------------------------------------------

/// **A replaced material hands its old GPU copy to the eviction.**
///
/// The material is made again under its uuid; the old copy leaves the
/// store and waits for the eviction to free it after the render.
#[test]
fn a_replaced_material_hands_its_old_copy_to_the_eviction() {
    let store = AssetStore::new();
    let projection = ProjectionRegistry::new(store.clone());
    let device = RecordingDevice::default();
    let eviction = Mutex::new(AssetEviction::new());
    let uuid = AssetUUID::new_v5("materials/plain.kmat");
    let land = |roughness: f32| {
        store
            .store::<Box<dyn Material>>()
            .write()
            .expect("the material store")
            .insert(
                uuid,
                AssetHandle::new(Box::new(StandardMaterial {
                    roughness,
                    ..Default::default()
                }) as Box<dyn Material>),
            );
    };
    let resident = || {
        store
            .store::<GpuMaterial>()
            .read()
            .expect("the gpu material store")
            .get(&uuid)
            .cloned()
    };
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid));
    let sync = || {
        projection.sync_materials(
            &world,
            Tick(0),
            &device,
            &LayoutOnlyPipelines,
            Some(&eviction),
        );
    };

    land(0.5);
    sync();
    let Some(first) = resident() else {
        panic!("the landed material is resident");
    };
    land(0.9);
    sync();

    let Some(second) = resident() else {
        panic!("the replaced material is resident under the same uuid");
    };
    assert_ne!(second.bind_group, first.bind_group, "made again");
    assert_eq!(
        eviction.lock().expect("the eviction").retired_count(),
        1,
        "the old copy waits for the eviction to free it"
    );
}

// --- A resync ------------------------------------------------------------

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

/// **A resync lets go of a material gone from both stores.**
///
/// The material was named and resident, then its entity went and the
/// eviction freed its GPU copy, then its copy left the store in a run of
/// more arrivals than the journal keeps. After the resync, nothing the
/// residency remembers holds it.
#[test]
fn a_resync_lets_go_of_a_material_gone_from_both_stores() {
    let store = AssetStore::new();
    let projection = ProjectionRegistry::new(store.clone());
    let device = Arc::new(RecordingDevice::default());
    let eviction = Mutex::new(AssetEviction::new());
    let counted = AssetUUID::new_v5("materials/counted.kmat");
    let busy = AssetUUID::new_v5("materials/busy.kmat");
    let alive = Arc::new(());
    let materials = store.store::<Box<dyn Material>>();
    materials.write().expect("the material store").insert(
        counted,
        AssetHandle::new(Box::new(Counted {
            _alive: Arc::clone(&alive),
        }) as Box<dyn Material>),
    );
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Box<dyn Material>>::Asset(counted));
    let sync = |world: &World| {
        projection.sync_materials(
            world,
            Tick(0),
            &*device,
            &LayoutOnlyPipelines,
            Some(&eviction),
        );
    };
    sync(&world);
    assert!(
        store
            .store::<GpuMaterial>()
            .read()
            .expect("the gpu material store")
            .contains(&counted),
        "the premise: resident"
    );

    world.despawn(entity);
    eviction
        .lock()
        .expect("the eviction")
        .tick(&world, &maintenance_runtime(&store, &device));
    {
        let mut materials = materials.write().expect("the material store");
        materials.remove(&counted);
        for _ in 0..=crate::assets::ARRIVALS_KEPT {
            materials.insert(
                busy,
                AssetHandle::new(Box::new(StandardMaterial::default()) as Box<dyn Material>),
            );
        }
    }
    sync(&world);

    assert_eq!(
        Arc::strong_count(&alive),
        1,
        "nothing the residency remembers holds the material gone from both stores"
    );
}

// --- The eviction --------------------------------------------------------

/// **A material the eviction freed holds no texture copy any more.**
///
/// Nothing names it, so the eviction frees its GPU copy while its CPU copy
/// stays in the store; the residency's next run lets go of the texture
/// copies it was built from.
#[test]
fn a_material_the_eviction_freed_holds_no_texture_copy() {
    let store = AssetStore::new();
    let projection = ProjectionRegistry::new(store.clone());
    let device = Arc::new(RecordingDevice::default());
    let eviction = Mutex::new(AssetEviction::new());
    let uuid = AssetUUID::new_v5("materials/painted.kmat");
    let paint = AssetUUID::new_v5("textures/paint.png");
    store
        .store::<CpuTexture>()
        .write()
        .expect("the texture store")
        .insert(paint, rgba8_texture(1, 1));
    store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the material store")
        .insert(
            uuid,
            AssetHandle::new(Box::new(StandardMaterial {
                base_color_texture: Some(paint),
                ..Default::default()
            }) as Box<dyn Material>),
        );
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid));
    let sync = |world: &World| {
        projection.sync_materials(
            world,
            Tick(0),
            &*device,
            &LayoutOnlyPipelines,
            Some(&eviction),
        );
    };
    let holds = || {
        projection
            .material_waits
            .lock()
            .expect("the material waits")
            .holds_built_from(&uuid)
    };
    sync(&world);
    assert!(
        holds(),
        "the premise: resident, built from the texture's copy"
    );

    world.despawn(entity);
    eviction
        .lock()
        .expect("the eviction")
        .tick(&world, &maintenance_runtime(&store, &device));
    assert!(
        !store
            .store::<GpuMaterial>()
            .read()
            .expect("the gpu material store")
            .contains(&uuid),
        "the premise: its GPU copy is freed"
    );
    sync(&world);

    assert!(
        !holds(),
        "the residency lets go of the texture copies a freed material was built from"
    );
}
