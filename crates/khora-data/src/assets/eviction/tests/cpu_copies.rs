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

//! CPU copies under the liveness rule: a stored value nothing names, and of
//! which no device copy is held, in flight or kept, falls asleep under its
//! kind's store and is removed from the store once it has slept long enough.

use khora_core::asset::{kinds, StandardMaterial};
use khora_core::math::Extent3D;
use khora_core::renderer::api::gpu_scene::create_cube;
use khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureUsage,
};
use khora_core::sync::RwLockExt;
use khora_core::time::SharedTime;

use super::*;
use crate::assets::eviction::Holder;
use crate::assets::{ArrivalKind, ArrivalsRead};
use crate::residency::{GpuTexture, TextureForm, TextureOnGpu};

/// The reader these tests follow a store's arrivals as.
const WATCHER: &str = "cpu_copies_tests";

/// A liveness whose copies sleep `runs` runs and `seconds` seconds, `frees` going a run.
fn sleeping(runs: u32, seconds: f64, frees: usize) -> LivenessConfig {
    LivenessConfig {
        min_dormant_runs: runs,
        max_dormant_seconds: seconds,
        frees_per_run: frees,
    }
}

/// Advances the real clock `runtime` holds by `seconds`.
fn advance_real(runtime: &Runtime, seconds: f64) {
    runtime
        .resources
        .get::<SharedTime>()
        .expect("the runtime holds a clock")
        .write_recovered()
        .advance_real_seconds(seconds);
}

/// Returns whether the store holds a CPU copy of `A` under `uuid`.
fn stored<A: khora_core::asset::Stored>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read().unwrap().contains(&uuid)
}

/// Stores a 1 × 1 RGBA texture under `uuid`, as a decode lands it.
fn store_texture(store: &AssetStore, uuid: AssetUUID) {
    store.store::<CpuTexture>().write().unwrap().insert(
        uuid,
        AssetHandle::new(CpuTexture {
            pixels: vec![255; 4],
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
}

/// Stores a cube mesh under `uuid`.
fn store_mesh(store: &AssetStore, uuid: AssetUUID) {
    store
        .store::<Mesh>()
        .write()
        .unwrap()
        .insert(uuid, AssetHandle::new(create_cube(1.0)));
}

/// Stores a material naming `texture` as its base colour under `uuid`.
fn store_material(store: &AssetStore, uuid: AssetUUID, texture: AssetUUID) {
    let material: Box<dyn Material> = Box::new(StandardMaterial {
        base_color_texture: Some(texture),
        ..Default::default()
    });
    store
        .store::<Box<dyn Material>>()
        .write()
        .unwrap()
        .insert(uuid, AssetHandle::new(material));
}

/// Returns the uuid of `source`'s copy in `form`, listed in the texture residency's form index.
fn texture_form(store: &AssetStore, source: AssetUUID, form: TextureForm) -> AssetUUID {
    store
        .ledger::<ResidencyLedger<TextureOnGpu>>()
        .lineage
        .forms
        .lock()
        .unwrap()
        .insert(source, form)
}

/// Stores a GPU texture copy under `copy`, its ids from `base`.
fn store_gpu_texture(store: &AssetStore, copy: AssetUUID, base: usize) {
    store.store::<GpuTexture>().write().unwrap().insert(
        copy,
        AssetHandle::new(GpuTexture {
            texture: TextureId(base),
            view: TextureViewId(base + 1),
            format: TextureFormat::Rgba8Unorm,
        }),
    );
}

/// **An unnamed CPU copy is freed after its device copies, never while one is held.**
///
/// A texture nothing names, with a GPU copy in its base form and one in its
/// sRGB form: the first maintenance frees the two device copies and keeps
/// the pixels, still held by a copy made from them when that maintenance
/// looked; the next one frees the pixels.
#[test]
fn an_unnamed_cpu_copy_is_freed_after_its_device_copies() {
    let store = AssetStore::new();
    let world = World::new();
    let texture = AssetUUID::new();
    store_texture(&store, texture);
    store_gpu_texture(&store, texture, 40);
    let srgb = texture_form(&store, texture, TextureForm::Srgb);
    store_gpu_texture(&store, srgb, 50);
    let device = Arc::new(DestroyRecorder::default());
    let runtime = runtime_with(&store, device.clone());
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        !stored::<GpuTexture>(&store, texture) && !stored::<GpuTexture>(&store, srgb),
        "the premise: nothing names the texture, its device copies are freed"
    );
    assert!(
        stored::<CpuTexture>(&store, texture),
        "its pixels stay while a copy made from them is held"
    );

    eviction.tick(&world, &runtime);
    assert!(
        !stored::<CpuTexture>(&store, texture),
        "no copy made from them held any more: the pixels are freed"
    );
}

/// **An unnamed CPU copy stays while a copy of one of its forms is in flight.**
///
/// The sRGB copy of a texture nothing names is being made off the frame:
/// the pixels stay however many maintenances pass. Once the filing is taken
/// back, they are freed.
#[test]
fn an_unnamed_cpu_copy_stays_while_a_copy_of_it_is_in_flight() {
    let store = AssetStore::new();
    let world = World::new();
    let texture = AssetUUID::new();
    store_texture(&store, texture);
    let srgb = texture_form(&store, texture, TextureForm::Srgb);
    let ledger = store.ledger::<ResidencyLedger<TextureOnGpu>>();
    ledger.file_in_flight(srgb, 1, Vec::new());
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    let mut eviction = AssetEviction::new();

    for run in 0..5 {
        eviction.tick(&world, &runtime);
        assert!(
            stored::<CpuTexture>(&store, texture),
            "maintenance {run}: a copy of it is in flight, the pixels stay"
        );
    }

    assert!(ledger.take_in_flight(&srgb).is_some());
    eviction.tick(&world, &runtime);
    eviction.tick(&world, &runtime);
    assert!(
        !stored::<CpuTexture>(&store, texture),
        "nothing made from it any more: the pixels are freed"
    );
}

/// **A named CPU copy is never freed, however many runs and seconds pass.**
///
/// A mesh a component names, a material a component names, and the texture
/// that material names: none of their CPU copies goes.
#[test]
fn a_named_cpu_copy_is_never_freed() {
    let store = AssetStore::new();
    let mut world = World::new();
    let [mesh, material, texture] = [(); 3].map(|()| AssetUUID::new());
    store_mesh(&store, mesh);
    store_material(&store, material, texture);
    store_texture(&store, texture);
    spawn_mesh_ref(&mut world, mesh);
    spawn_material_ref(&mut world, material);
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    let mut eviction = AssetEviction::new();

    for run in 0..10 {
        advance_real(&runtime, 100.0);
        eviction.tick(&world, &runtime);
        assert!(
            stored::<Mesh>(&store, mesh)
                && stored::<Box<dyn Material>>(&store, material)
                && stored::<CpuTexture>(&store, texture),
            "maintenance {run}: every named copy stays"
        );
    }
    for (holder, uuid) in [
        (Holder::Store(kinds::MESH), mesh),
        (Holder::Store(kinds::MATERIAL), material),
        (Holder::Store(kinds::TEXTURE), texture),
    ] {
        assert_eq!(
            eviction.dormancy().dormant(holder, uuid),
            None,
            "a named copy never sleeps"
        );
    }
}

/// **A value made in code that nothing names sleeps, then is freed.**
///
/// A mesh stored under a fresh uuid, as a game adds one, never named: it
/// falls asleep under the mesh store, stays for the floor of runs and for
/// the sleep in seconds, and is freed once both have passed. One a component
/// names as made stays.
#[test]
fn a_made_value_nothing_names_is_freed() {
    let store = AssetStore::new();
    let mut world = World::new();
    let made = AssetUUID::new();
    let kept = AssetUUID::new();
    store_mesh(&store, made);
    store_mesh(&store, kept);
    world.spawn(AssetRef::<Mesh>::Made(kept));
    let mut runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    runtime.resources.insert(sleeping(2, 30.0, 16));
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        eviction
            .dormancy()
            .dormant(Holder::Store(kinds::MESH), made)
            .is_some(),
        "nothing names it: it sleeps under the mesh store"
    );
    for run in 0..4 {
        advance_real(&runtime, 5.0);
        eviction.tick(&world, &runtime);
        assert!(
            stored::<Mesh>(&store, made),
            "maintenance {run}: asleep less than thirty seconds, it stays"
        );
    }

    advance_real(&runtime, 10.0);
    eviction.tick(&world, &runtime);
    assert!(
        !stored::<Mesh>(&store, made),
        "asleep thirty seconds and more than two runs: it is freed"
    );
    assert!(
        stored::<Mesh>(&store, kept),
        "the made mesh a component names stays"
    );
}

/// **A CPU copy freed leaves the store as a `Gone` arrival.**
#[test]
fn a_freed_cpu_copy_is_a_gone_arrival() {
    let store = AssetStore::new();
    let world = World::new();
    let mesh = AssetUUID::new();
    store_mesh(&store, mesh);
    let _ = store.store::<Mesh>().read().unwrap().arrivals(WATCHER);
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);

    assert!(
        !stored::<Mesh>(&store, mesh),
        "the premise: nothing names it, it is freed"
    );
    let ArrivalsRead::Since(arrivals) = store.store::<Mesh>().read().unwrap().arrivals(WATCHER)
    else {
        panic!("the store is watched first");
    };
    assert!(
        arrivals
            .iter()
            .any(|arrival| arrival.uuid == mesh && arrival.kind == ArrivalKind::Gone),
        "its leaving is read as gone: {arrivals:?}"
    );
}

/// **CPU and device copies share the frees of a run.**
///
/// One free a run: a mesh's CPU copy and a material's GPU copy, both
/// unnamed, are freed one a maintenance.
#[test]
fn cpu_and_device_copies_share_the_frees_of_a_run() {
    let store = AssetStore::new();
    let world = World::new();
    let mesh = AssetUUID::new();
    let material = AssetUUID::new();
    store_mesh(&store, mesh);
    cache_material(&store, material);
    let mut runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    runtime.resources.insert(sleeping(0, 0.0, 1));
    let mut eviction = AssetEviction::new();
    let held = |store: &AssetStore| {
        usize::from(stored::<Mesh>(store, mesh))
            + usize::from(stored::<GpuMaterial>(store, material))
    };

    eviction.tick(&world, &runtime);
    assert_eq!(held(&store), 1, "one free a run: one of the two goes");

    eviction.tick(&world, &runtime);
    assert_eq!(held(&store), 0, "the other goes the run after");
}
