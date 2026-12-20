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

//! Pinned assets under the liveness rule: a value a scope pins is named, so
//! neither it nor its device copies fall asleep, and it is freed once unpinned.

use khora_core::asset::{kinds, NamedAsset};
use khora_core::renderer::api::gpu_scene::create_cube;
use khora_core::sync::RwLockExt;
use khora_core::time::SharedTime;

use super::*;
use crate::assets::eviction::Holder;
use crate::assets::AssetPins;

/// Returns whether the store holds a copy of `A` under `uuid`.
fn stored<A: khora_core::asset::Stored>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read().unwrap().contains(&uuid)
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

/// **A value only a pin names never sleeps, and goes once unpinned.**
///
/// A mesh nothing in the world names, stored with a GPU copy, is pinned
/// under a scope. Copies sleep zero runs and zero seconds, and many runs
/// and seconds pass: both copies stay and neither is dormant. Once the scope
/// is unpinned, both are freed within two runs.
#[test]
fn a_pinned_value_never_sleeps() {
    let store = AssetStore::new();
    let world = World::new();
    let mesh = AssetUUID::new();
    store
        .store::<Mesh>()
        .write()
        .unwrap()
        .insert(mesh, AssetHandle::new(create_cube(1.0)));
    cache_mesh(&store, mesh);
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    let pins = store.ledger::<AssetPins>();
    pins.pin("level", NamedAsset::asset(mesh, kinds::MESH));
    let mut eviction = AssetEviction::new();

    for run in 0..10 {
        advance_real(&runtime, 100.0);
        eviction.tick(&world, &runtime);
        assert!(
            stored::<Mesh>(&store, mesh) && stored::<GpuMesh>(&store, mesh),
            "maintenance {run}: the pinned mesh and its GPU copy stay"
        );
    }
    for holder in [Holder::Store(kinds::MESH), Holder::Copies(MeshOnGpu::NAME)] {
        assert_eq!(
            eviction.dormancy().dormant(holder, mesh),
            None,
            "a pinned copy never sleeps ({holder:?})"
        );
    }

    pins.unpin("level");
    eviction.tick(&world, &runtime);
    eviction.tick(&world, &runtime);
    assert!(
        !stored::<GpuMesh>(&store, mesh),
        "unpinned, nothing names it: its GPU copy is freed"
    );
    assert!(
        !stored::<Mesh>(&store, mesh),
        "unpinned, nothing names it: its stored value is freed"
    );
}

/// **A pinned texture keeps its UI atlas copy with no image showing it.**
///
/// A `UiImage` shows a texture, placed in the UI atlas. The texture is pinned
/// and the image despawned: the pin names it, so its atlas copy stays like
/// any other device copy, ready for the next level's image.
#[test]
fn a_pinned_texture_keeps_its_atlas_copy() {
    use khora_core::math::Extent3D;
    use khora_core::renderer::api::resource::{
        CpuTexture, SampleCount, TextureDimension, TextureUsage,
    };

    use crate::gpu::tests::device::RecordingDevice;
    use crate::residency::{ImageOnGpu, UiImageRect};
    use crate::ui::{UiImage, UiImageAtlas};

    let badge = AssetUUID::new_v5("textures/badge.png");
    let store = AssetStore::new();
    store.store::<CpuTexture>().write().unwrap().insert(
        badge,
        AssetHandle::new(CpuTexture {
            pixels: vec![255; 16],
            size: Extent3D {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
        }),
    );
    let mut runtime = runtime_with(&store, Arc::new(RecordingDevice::default()));
    runtime
        .resources
        .insert(Arc::new(UiImageAtlas::with_size(64)));
    let mut world = World::new();
    let image = world.spawn(UiImage {
        texture: Some(AssetRef::Asset(badge)),
    });
    run_on_the_frame::<ImageOnGpu>(&mut world, &runtime);
    assert!(
        stored::<UiImageRect>(&store, badge),
        "the premise: the image is placed in the atlas"
    );

    store
        .ledger::<AssetPins>()
        .pin("level2", NamedAsset::asset(badge, kinds::TEXTURE));
    assert!(world.despawn(image), "the premise: the image is despawned");
    let mut eviction = AssetEviction::new();
    for run in 0..3 {
        run_on_the_frame::<ImageOnGpu>(&mut world, &runtime);
        eviction.tick(&world, &runtime);
        assert!(
            stored::<CpuTexture>(&store, badge),
            "maintenance {run}: the pinned texture stays stored"
        );
        assert!(
            stored::<UiImageRect>(&store, badge),
            "maintenance {run}: the pinned texture keeps its atlas copy"
        );
    }
}

/// **A local pinned by its name alone keeps its bytes.**
///
/// Two procedural meshes are built from their references and uploaded. One
/// stays named by its entity; the other's entity is despawned, and a scope
/// pins it by its name alone, which keeps no source to rebuild it from. Under
/// a zero sleep the eviction sheds the first, and never the second.
#[test]
fn a_local_pinned_by_its_name_alone_keeps_its_bytes() {
    use khora_core::asset::{ProceduralMesh, ProceduralMeshKind, ReferenceForm};

    use crate::assets::AssetReferences;
    use crate::gpu::tests::device::RecordingDevice;

    let store = AssetStore::new();
    let mut world = World::new();
    let runtime = runtime_with(&store, Arc::new(RecordingDevice::default()));
    let [kept, pinned] = [
        ProceduralMesh::unit_cube(),
        ProceduralMesh::new(ProceduralMeshKind::Cube, [2.0, 0.0, 0.0, 0.0]),
    ]
    .map(AssetRef::<Mesh>::Local);
    for reference in [&kept, &pinned] {
        reference.references_building(&store, &mut Vec::new());
    }
    world.spawn(kept.clone());
    let leaving = world.spawn(pinned.clone());
    run_meshes(&mut world, &runtime);
    assert!(
        stored::<GpuMesh>(&store, kept.uuid()) && stored::<GpuMesh>(&store, pinned.uuid()),
        "the premise: both meshes are uploaded"
    );

    store.ledger::<AssetPins>().pin(
        "level",
        NamedAsset {
            uuid: pinned.uuid(),
            kind: kinds::MESH,
            form: ReferenceForm::Local,
        },
    );
    assert!(
        world.despawn(leaving),
        "the premise: its entity is despawned"
    );
    let mut eviction = AssetEviction::new();
    for _ in 0..3 {
        run_meshes(&mut world, &runtime);
        eviction.tick(&world, &runtime);
    }

    let is_shed = |uuid: AssetUUID| store.store::<Mesh>().read_recovered().is_shed(&uuid);
    assert!(
        is_shed(kept.uuid()),
        "the premise: a local its entity names is shed once uploaded"
    );
    assert!(
        !is_shed(pinned.uuid()) && stored::<Mesh>(&store, pinned.uuid()),
        "a local pinned by its name alone keeps its bytes"
    );
    assert!(stored::<GpuMesh>(&store, pinned.uuid()), "and its GPU copy");
}
