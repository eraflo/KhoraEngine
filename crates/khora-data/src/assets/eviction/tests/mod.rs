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

//! Tests of the asset eviction, by behaviour; the helpers they share live
//! here: GPU copies made by hand, the store and reference helpers, and the
//! runs of the mesh and material residencies.

mod cpu_copies;
mod laid_photos;
mod liveness;
mod orphans;
mod pins;
mod retirement;
mod shedding;

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use khora_core::asset::{AssetHandle, AssetUUID, InlineMaterial, Material};
use khora_core::lane::OutputDeck;
use khora_core::math::Extent3D;
use khora_core::renderer::api::command::{BindGroupDescriptor, BindGroupLayoutId};
use khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh};
use khora_core::renderer::api::material::GpuMaterial;
use khora_core::renderer::api::pipeline::PrimitiveTopology;
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, BufferUsage, ImageAspect, IndexFormat, SampleCount, SamplerId,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsage, TextureViewDescriptor,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::Residency;
use khora_core::Runtime;
use khora_testkit::{FakeGpu, FakePipelines, GpuKind};

use super::{AssetEviction, LivenessConfig};
use crate::assets::AssetStore;
use crate::ecs::{AssetRef, Observer, SystemContext, World};
use crate::gpu::tests::free_unnamed_at_once;
use crate::gpu::SharedSamplers;
use crate::residency::{run_residency, GpuTexture, MaterialOnGpu, MeshOnGpu, ResidencyLedger};

/// A runtime holding `store`, `gpu`, a pipeline system, the shared
/// samplers and a clock, where the eviction and the residencies reach them.
///
/// A copy nothing names is freed by the first maintenance that sees it unnamed.
fn runtime_with(store: &AssetStore, gpu: &FakeGpu) -> Runtime {
    let mut runtime = Runtime::default();
    runtime.resources.insert(store.clone());
    runtime
        .resources
        .insert(Arc::new(FakePipelines::default()) as Arc<dyn PipelineSystem>);
    runtime.resources.insert(SharedSamplers {
        linear_repeat: SamplerId(0),
    });
    runtime
        .backends
        .insert(Arc::new(gpu.clone()) as Arc<dyn GraphicsDevice>);
    free_unnamed_at_once(&mut runtime);
    runtime
}

/// Runs the residency `R` once on the frame, as the scheduler's runner does.
///
/// Its first run reads the whole store: a GPU copy whose source the store
/// lacks is taken out of the store and retired.
fn run_on_the_frame<R: Residency>(world: &mut World, runtime: &Runtime) {
    let observer = Observer::DataSystem(R::NAME);
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: world.observer_resumes(observer),
        scope: None,
    };
    let tick = world.begin_run();
    run_residency::<R>(world, runtime, &mut OutputDeck::new(), ctx);
    world.note_observer_run(observer, tick);
    world.end_run();
}

/// Runs the mesh residency once, as the scheduler's runner does.
fn run_meshes(world: &mut World, runtime: &Runtime) {
    run_on_the_frame::<MeshOnGpu>(world, runtime);
}

/// Runs the material residency once, as the scheduler's runner does.
fn run_materials(world: &mut World, runtime: &Runtime) {
    run_on_the_frame::<MaterialOnGpu>(world, runtime);
}

/// Returns how many retired GPU meshes wait for the next maintenance.
fn retired_meshes(store: &AssetStore) -> usize {
    store.ledger::<ResidencyLedger<MeshOnGpu>>().retired_count()
}

/// Returns how many retired GPU materials wait for the next maintenance.
fn retired_materials(store: &AssetStore) -> usize {
    store
        .ledger::<ResidencyLedger<MaterialOnGpu>>()
        .retired_count()
}

/// Makes an empty buffer on `gpu`.
fn made_buffer(gpu: &FakeGpu) -> BufferId {
    gpu.create_buffer(&BufferDescriptor {
        label: None,
        size: 4,
        usage: BufferUsage::COPY_DST,
        mapped_at_creation: false,
    })
    .expect("a buffer")
}

/// Makes a texture's copy on `gpu`: a 1 × 1 texture and its view.
fn made_texture(gpu: &FakeGpu) -> GpuTexture {
    let format = TextureFormat::Rgba8Unorm;
    let texture = gpu
        .create_texture(&TextureDescriptor {
            label: None,
            size: Extent3D {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsage::TEXTURE_BINDING,
            view_formats: Cow::Borrowed(&[]),
        })
        .expect("a texture");
    let whole = TextureViewDescriptor {
        label: None,
        format: None,
        dimension: None,
        aspect: ImageAspect::All,
        base_mip_level: 0,
        mip_level_count: None,
        base_array_layer: 0,
        array_layer_count: None,
    };
    let view = gpu.create_texture_view(texture, &whole).expect("a view");
    GpuTexture {
        texture,
        view,
        format,
    }
}

/// Makes a material's copy on `gpu`: a uniform buffer and a bind group of its own, no texture bound.
fn made_material(gpu: &FakeGpu) -> GpuMaterial {
    let uniform_buffer = made_buffer(gpu);
    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: BindGroupLayoutId(0),
            entries: &[],
        })
        .expect("a bind group");
    GpuMaterial {
        uniform_buffer,
        base_color_view: None,
        metallic_roughness_view: None,
        normal_view: None,
        emissive_view: None,
        occlusion_view: None,
        specular_view: None,
        specular_color_view: None,
        sampler: SamplerId(0),
        bind_group,
        variant: ShaderVariantKey::empty(),
        double_sided: false,
        blend: false,
    }
}

/// Makes a mesh's copy on `gpu`: two buffers of its own.
fn made_mesh(gpu: &FakeGpu) -> GpuMesh {
    GpuMesh {
        vertex_buffer: made_buffer(gpu),
        index_buffer: made_buffer(gpu),
        index_count: 0,
        index_format: IndexFormat::Uint32,
        primitive_topology: PrimitiveTopology::TriangleList,
    }
}

/// Stores `copy` under `uuid`; the entity naming it, if any, is spawned apart.
fn cache<A: khora_core::asset::Stored>(store: &AssetStore, uuid: AssetUUID, copy: A) {
    let store = store.store::<A>();
    store.write().unwrap().insert(uuid, AssetHandle::new(copy));
}

fn material_count(store: &AssetStore) -> usize {
    store.store::<GpuMaterial>().read().unwrap().len()
}

fn mesh_count(store: &AssetStore) -> usize {
    store.store::<GpuMesh>().read().unwrap().len()
}

/// Spawns an entity whose `AssetRef<Box<dyn Material>>` names `uuid`, making `uuid` live.
fn spawn_material_ref(world: &mut World, uuid: AssetUUID) -> khora_core::ecs::entity::EntityId {
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid))
}

/// Spawns an entity whose `AssetRef<Mesh>` names `uuid`, making `uuid` live.
fn spawn_mesh_ref(world: &mut World, uuid: AssetUUID) {
    world.spawn(AssetRef::<Mesh>::Asset(uuid));
}
