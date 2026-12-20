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

//! Shedding: a named stored value whose device copies are all made, and that
//! no CPU reader wants, drops its bytes and keeps its generation, to be read
//! again on demand.

use khora_core::asset::{StandardMaterial, Stored};
use khora_core::math::Extent3D;
use khora_core::renderer::api::gpu_scene::create_cube;
use khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureUsage,
};
use khora_core::residency::Form;
use khora_core::sync::RwLockExt;
use khora_core::time::SharedTime;

use super::*;
use crate::assets::{
    ArrivalKind, ArrivalsRead, AssetReferenceRegistration, CpuReaderRegistration, Rereadable,
};
use crate::gpu::tests::device::RecordingDevice;
use crate::residency::{GpuTexture, TextureForm, TextureOnGpu, Wanted};

/// The holder name of [`Picked`], the meshes the test picker reads on the CPU.
const PICKED: &str = "EvictionTestsPicked";

/// A resource naming the meshes a test picker reads on the CPU.
#[derive(serde::Serialize)]
struct Picked(Vec<AssetRef<Mesh>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Picked>(PICKED)
}

inventory::submit!(CpuReaderRegistration::of::<Mesh>(
    "eviction_tests_picker",
    Wanted::NamedBy(&[PICKED])
));

/// A runtime making the copies on the frame, on a device that makes every copy.
///
/// A copy nothing names is freed by the first maintenance that sees it unnamed.
fn runtime_on_a_device(store: &AssetStore) -> Runtime {
    runtime_with(store, Arc::new(RecordingDevice::default()))
}

/// Runs `count` frames of the residencies, in their order: meshes, textures, then materials.
fn frames(world: &mut World, runtime: &Runtime, count: usize) {
    for _ in 0..count {
        run_meshes(world, runtime);
        run_on_the_frame::<TextureOnGpu>(world, runtime);
        run_materials(world, runtime);
    }
}

/// Returns whether the store holds a value of `A` under `uuid`.
fn holds<A: Stored>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read_recovered().contains(&uuid)
}

/// Returns whether the copy of `A` the store keeps under `uuid` is shed.
fn is_shed<A: Stored>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read_recovered().is_shed(&uuid)
}

/// Returns the generation of the copy of `A` the store keeps under `uuid`.
fn generation<A: Stored>(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    store.store::<A>().read_recovered().generation(&uuid)
}

/// Returns whether the GPU copy of the texture `uuid` in `form` is held.
fn holds_gpu_texture(store: &AssetStore, uuid: AssetUUID, form: TextureForm) -> bool {
    holds::<GpuTexture>(store, AssetUUID::form_of(uuid, form.label()))
}

/// Marks the value of `A` stored under `uuid` as read from a file, at its present generation.
fn mark_read_from_a_file<A: Stored>(store: &AssetStore, uuid: AssetUUID) {
    let generation = generation::<A>(store, uuid).expect("the value was just stored");
    store.ledger::<Rereadable>().mark(uuid, generation);
}

/// Lands a decoded 1 × 1 RGBA texture under `uuid`, filled with `fill`, as the asset service does.
fn land_texture(store: &AssetStore, uuid: AssetUUID, fill: u8) {
    store.store::<CpuTexture>().write_recovered().insert(
        uuid,
        AssetHandle::new(CpuTexture {
            pixels: vec![fill; 4],
            size: Extent3D {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
        }),
    );
    mark_read_from_a_file::<CpuTexture>(store, uuid);
}

/// Lands a cube mesh under `uuid`, as the asset service does.
fn land_mesh(store: &AssetStore, uuid: AssetUUID) {
    store
        .store::<Mesh>()
        .write_recovered()
        .insert(uuid, AssetHandle::new(create_cube(1.0)));
    mark_read_from_a_file::<Mesh>(store, uuid);
}

/// Lands `material` under `uuid`, as the asset service does.
fn land_material(store: &AssetStore, uuid: AssetUUID, material: StandardMaterial) {
    store.store::<Box<dyn Material>>().write_recovered().insert(
        uuid,
        AssetHandle::new(Box::new(material) as Box<dyn Material>),
    );
    mark_read_from_a_file::<Box<dyn Material>>(store, uuid);
}

/// A material reading `texture` as its base colour, the texture's sRGB form.
fn coloured_with(texture: AssetUUID) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(texture),
        ..Default::default()
    }
}

/// A material reading `texture` as its normal map, the texture's normal form.
fn bumped_with(texture: AssetUUID) -> StandardMaterial {
    StandardMaterial {
        normal_map: Some(texture),
        ..Default::default()
    }
}

/// Lands a texture and a material reading it as colour, names the material, and plays frames until both are on the GPU.
///
/// Returns the texture's and the material's uuids and the material's entity.
fn uploaded_texture(
    store: &AssetStore,
    world: &mut World,
    runtime: &Runtime,
) -> (AssetUUID, AssetUUID, khora_core::ecs::entity::EntityId) {
    let (texture, material) = (AssetUUID::new(), AssetUUID::new());
    land_texture(store, texture, 255);
    land_material(store, material, coloured_with(texture));
    let entity = spawn_material_ref(world, material);
    frames(world, runtime, 4);
    assert!(
        holds_gpu_texture(store, texture, TextureForm::Srgb)
            && holds::<GpuMaterial>(store, material),
        "the premise: the texture and its material are on the GPU"
    );
    (texture, material, entity)
}

/// **A texture sheds its pixels once uploaded.**
///
/// A material a component names reads the texture: once every form asked of
/// it is on the GPU, and no CPU reader wants it, the maintenance drops its
/// pixels. Its generation is kept, and its device copies stay.
#[test]
fn a_texture_sheds_its_pixels_once_uploaded() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let (texture, _, _) = uploaded_texture(&store, &mut world, &runtime);
    let kept = generation::<CpuTexture>(&store, texture);

    AssetEviction::new().tick(&world, &runtime);

    assert!(
        is_shed::<CpuTexture>(&store, texture),
        "its pixels are shed"
    );
    assert!(
        !holds::<CpuTexture>(&store, texture),
        "the store holds no pixels"
    );
    assert_eq!(
        generation::<CpuTexture>(&store, texture),
        kept,
        "its generation is kept"
    );
    assert!(
        holds_gpu_texture(&store, texture, TextureForm::Srgb),
        "its device copy stays"
    );
}

/// **A pinned texture sheds its pixels once uploaded, as an unpinned one.**
///
/// A pin keeps a value named; it reads no bytes. The texture a named
/// material reads is also pinned: once on the GPU, its pixels are shed all
/// the same, to be read again from its file on demand.
#[test]
fn a_pinned_texture_sheds_its_pixels_once_uploaded() {
    use khora_core::asset::{kinds, NamedAsset};

    use crate::assets::AssetPins;

    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let (texture, _, _) = uploaded_texture(&store, &mut world, &runtime);
    store
        .ledger::<AssetPins>()
        .pin("always", NamedAsset::asset(texture, kinds::TEXTURE));

    AssetEviction::new().tick(&world, &runtime);

    assert!(
        is_shed::<CpuTexture>(&store, texture),
        "a pin reads no pixels: they are shed"
    );
    assert!(
        holds_gpu_texture(&store, texture, TextureForm::Srgb),
        "its device copy stays"
    );
}

/// **A mesh the editor picks keeps its vertices.**
///
/// A CPU reader reads the meshes a picker names. A mesh it names keeps its
/// vertices once on the GPU; a mesh only a component names sheds them.
#[test]
fn a_mesh_the_editor_picks_keeps_its_vertices() {
    let store = AssetStore::new();
    let mut world = World::new();
    let mut runtime = runtime_on_a_device(&store);
    let (picked, drawn) = (AssetUUID::new(), AssetUUID::new());
    land_mesh(&store, picked);
    land_mesh(&store, drawn);
    runtime
        .resources
        .insert(Picked(vec![AssetRef::Asset(picked)]));
    spawn_mesh_ref(&mut world, drawn);
    frames(&mut world, &runtime, 2);
    assert!(
        holds::<GpuMesh>(&store, picked) && holds::<GpuMesh>(&store, drawn),
        "the premise: both meshes are on the GPU"
    );

    AssetEviction::new().tick(&world, &runtime);

    assert!(
        holds::<Mesh>(&store, picked),
        "the mesh a CPU reader reads keeps its vertices"
    );
    assert!(
        is_shed::<Mesh>(&store, drawn),
        "the mesh no CPU reader reads sheds them"
    );
}

/// **A value made in code never sheds.**
///
/// A mesh stored under a fresh uuid and named as made has no file to be read
/// again from: on the GPU and named, it keeps its vertices however many
/// maintenances and seconds pass.
#[test]
fn a_made_value_never_sheds() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let made = AssetUUID::new();
    land_mesh(&store, made);
    world.spawn(AssetRef::<Mesh>::Made(made));
    frames(&mut world, &runtime, 2);
    assert!(
        holds::<GpuMesh>(&store, made),
        "the premise: the made mesh is on the GPU"
    );
    let mut eviction = AssetEviction::new();

    for run in 0..5 {
        runtime
            .resources
            .get::<SharedTime>()
            .expect("the runtime holds a clock")
            .write_recovered()
            .advance_real_seconds(100.0);
        eviction.tick(&world, &runtime);
        assert!(
            holds::<Mesh>(&store, made) && !is_shed::<Mesh>(&store, made),
            "maintenance {run}: the made mesh keeps its vertices"
        );
    }
}

/// **A copy with a form pending does not shed.**
///
/// A second material asks the texture in its normal form: until that copy is
/// made the pixels stay, then they are shed.
#[test]
fn a_copy_with_a_form_pending_does_not_shed() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let (texture, _, _) = uploaded_texture(&store, &mut world, &runtime);
    let bumped = AssetUUID::new();
    land_material(&store, bumped, bumped_with(texture));
    spawn_material_ref(&mut world, bumped);
    run_materials(&mut world, &runtime);
    assert!(
        !holds_gpu_texture(&store, texture, TextureForm::Normal),
        "the premise: the normal form is asked, not made"
    );
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        holds::<CpuTexture>(&store, texture),
        "a form asked and not made: the pixels stay"
    );

    frames(&mut world, &runtime, 4);
    assert!(
        holds_gpu_texture(&store, texture, TextureForm::Normal)
            && holds::<GpuMaterial>(&store, bumped),
        "the premise: the normal form and its material are made"
    );
    eviction.tick(&world, &runtime);
    assert!(
        is_shed::<CpuTexture>(&store, texture),
        "every form asked is made: the pixels are shed"
    );
}

/// **A value no device copy was made of keeps its bytes.**
///
/// A named mesh no residency has copied yet: shedding it would only have it
/// read again for its first upload.
#[test]
fn a_named_value_no_copy_was_made_of_keeps_its_bytes() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let mesh = AssetUUID::new();
    land_mesh(&store, mesh);
    spawn_mesh_ref(&mut world, mesh);

    AssetEviction::new().tick(&world, &runtime);

    assert!(
        holds::<Mesh>(&store, mesh) && !is_shed::<Mesh>(&store, mesh),
        "nothing made from it yet: it keeps its vertices"
    );
}

/// **A value whose copy is stale does not shed.**
///
/// The texture is replaced and its copies are not made again yet: the new
/// pixels stay until they are on the GPU, then they are shed.
#[test]
fn a_value_whose_copy_is_stale_does_not_shed() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let (texture, _, _) = uploaded_texture(&store, &mut world, &runtime);
    land_texture(&store, texture, 7);
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        holds::<CpuTexture>(&store, texture),
        "its copies were made from the old pixels: the new ones stay"
    );

    frames(&mut world, &runtime, 4);
    eviction.tick(&world, &runtime);
    assert!(
        is_shed::<CpuTexture>(&store, texture),
        "made again from them, the new pixels are shed"
    );
}

/// **A shed value nothing names any more is freed.**
///
/// The material naming a shed texture goes: its device copies are freed, then
/// the texture's, then the shed texture itself leaves the store as gone.
#[test]
fn a_shed_value_nothing_names_any_more_is_freed() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let (texture, _, entity) = uploaded_texture(&store, &mut world, &runtime);
    let mut eviction = AssetEviction::new();
    eviction.tick(&world, &runtime);
    assert!(
        is_shed::<CpuTexture>(&store, texture),
        "the premise: the texture is shed"
    );
    let _ = store
        .store::<CpuTexture>()
        .read_recovered()
        .arrivals("shedding_tests");

    assert!(world.despawn(entity), "the material's entity was alive");
    for _ in 0..6 {
        frames(&mut world, &runtime, 1);
        eviction.tick(&world, &runtime);
    }

    assert!(
        !store.store::<CpuTexture>().read_recovered().knows(&texture),
        "the shed texture is freed"
    );
    let ArrivalsRead::Since(arrivals) = store
        .store::<CpuTexture>()
        .read_recovered()
        .arrivals("shedding_tests")
    else {
        panic!("the store is watched first");
    };
    assert!(
        arrivals
            .iter()
            .any(|arrival| arrival.uuid == texture && arrival.kind == ArrivalKind::Gone),
        "its leaving is read as gone: {arrivals:?}"
    );
}

/// **Shedding shares the frees of a run.**
///
/// One free a run: of two textures ready to shed, one is shed a maintenance.
#[test]
fn shedding_shares_the_frees_of_a_run() {
    let store = AssetStore::new();
    let mut world = World::new();
    let mut runtime = runtime_on_a_device(&store);
    let (first, _, _) = uploaded_texture(&store, &mut world, &runtime);
    let (second, _, _) = uploaded_texture(&store, &mut world, &runtime);
    runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 1,
    });
    let shed_count = |store: &AssetStore| {
        usize::from(is_shed::<CpuTexture>(store, first))
            + usize::from(is_shed::<CpuTexture>(store, second))
    };
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert_eq!(shed_count(&store), 1, "one free a run: one is shed");

    eviction.tick(&world, &runtime);
    assert_eq!(shed_count(&store), 2, "the other is shed the run after");
}

/// **A value whose first copy is in flight keeps its bytes.**
///
/// The mesh's upload is filed off the frame and not made yet: the copy
/// request reads the vertices when it is made, so they stay until it lands.
#[test]
fn a_value_whose_first_copy_is_in_flight_keeps_its_bytes() {
    let store = AssetStore::new();
    let mut world = World::new();
    let mut runtime = runtime_on_a_device(&store);
    runtime
        .resources
        .insert(crate::residency::CopyRequest::<crate::gpu::Gpu>::channel());
    let mesh = AssetUUID::new();
    land_mesh(&store, mesh);
    spawn_mesh_ref(&mut world, mesh);
    let observer = Observer::DataSystem(MeshOnGpu::NAME);
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: world.observer_resumes(observer),
        scope: None,
    };
    crate::residency::run_residency_off_frame::<MeshOnGpu>(
        &mut world,
        &runtime,
        &mut khora_core::lane::OutputDeck::new(),
        ctx,
    );
    assert!(
        store
            .ledger::<ResidencyLedger<MeshOnGpu>>()
            .off_frame
            .in_flight
            .lock()
            .expect("the in-flight lock")
            .contains_key(&mesh),
        "the premise: the mesh's first upload is in flight"
    );

    AssetEviction::new().tick(&world, &runtime);

    assert!(
        holds::<Mesh>(&store, mesh),
        "its upload, in flight, reads the vertices: they stay"
    );
}

/// **A value a residency wants and has not copied yet keeps its bytes.**
///
/// The texture is on the GPU for its material; a `UiImage` then names it, and
/// the UI image residency has not placed it yet: its pixels stay for that
/// first placement.
#[test]
fn a_value_a_residency_has_not_copied_yet_keeps_its_bytes() {
    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_on_a_device(&store);
    let (texture, _, _) = uploaded_texture(&store, &mut world, &runtime);
    world.spawn(crate::ui::UiImage {
        texture: Some(AssetRef::Asset(texture)),
    });

    AssetEviction::new().tick(&world, &runtime);

    assert!(
        holds::<CpuTexture>(&store, texture),
        "the UI image residency has yet to place it: the pixels stay"
    );
}
