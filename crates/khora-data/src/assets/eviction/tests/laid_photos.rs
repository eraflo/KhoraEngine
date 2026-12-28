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
//! Assets a laid photo names under the liveness rule: neither they nor their device copies
//! fall asleep until the sheet is pressed.

use khora_core::asset::{kinds, Stored};
use khora_core::math::Extent3D;
use khora_core::renderer::api::gpu_scene::create_cube;
use khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureUsage,
};

use super::*;
use crate::assets::eviction::Holder;
use crate::gpu::tests::device::RecordingDevice;
use crate::residency::{ImageOnGpu, UiImageRect};
use crate::ui::{UiImage, UiImageAtlas};

/// Returns whether the store holds a copy of `A` under `uuid`.
fn stored<A: Stored>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.store::<A>().read().unwrap().contains(&uuid)
}

/// **A mesh only a photo names is kept, and freed once the sheet is pressed.**
///
/// A file's and one made in code, whose bytes nothing gives back, both with a GPU copy;
/// copies sleep zero runs and zero seconds.
#[test]
fn a_mesh_only_a_photo_names_never_sleeps() {
    let store = AssetStore::new();
    let mut world = World::new();
    let (file, made) = (AssetUUID::new(), AssetUUID::new());
    for mesh in [file, made] {
        let cube = AssetHandle::new(create_cube(1.0));
        let meshes = store.store::<Mesh>();
        meshes.write().unwrap().insert(mesh, cube);
        cache_mesh(&store, mesh);
    }
    let holders = [AssetRef::Asset(file), AssetRef::Made(made)];
    let holders = holders.map(|mesh: AssetRef<Mesh>| world.spawn(mesh));
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    world.lay_sheet();
    world.end_run();
    for holder in holders {
        assert!(world.despawn(holder));
    }

    let mut eviction = AssetEviction::new();
    for run in 0..6 {
        eviction.tick(&world, &runtime);
        for mesh in [file, made] {
            assert!(stored::<Mesh>(&store, mesh), "maintenance {run}: {mesh:?}");
            assert!(stored::<GpuMesh>(&store, mesh), "maintenance {run}: copy");
            for holder in [Holder::Store(kinds::MESH), Holder::Copies(MeshOnGpu::NAME)] {
                let asleep = eviction.dormancy().dormant(holder, mesh);
                assert_eq!(asleep, None, "maintenance {run}: {holder:?}");
            }
        }
    }

    world.press_sheet().expect("a sheet is laid");
    eviction.tick(&world, &runtime);
    eviction.tick(&world, &runtime);
    for mesh in [file, made] {
        assert!(!stored::<Mesh>(&store, mesh), "pressed: {mesh:?} goes");
        assert!(!stored::<GpuMesh>(&store, mesh), "pressed: its copy goes");
    }
}

/// **An image only a photo shows keeps its place in the UI atlas.**
///
/// The atlas holds what a UI image names: the photo's image does, so a wipe shows it with
/// nothing uploaded again.
#[test]
fn an_image_only_a_photo_shows_keeps_its_atlas_copy() {
    let badge = AssetUUID::new_v5("textures/badge.png");
    let store = AssetStore::new();
    let texture = CpuTexture {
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
    };
    let textures = store.store::<CpuTexture>();
    let handle = AssetHandle::new(texture);
    textures.write().unwrap().insert(badge, handle);
    let mut runtime = runtime_with(&store, Arc::new(RecordingDevice::default()));
    let atlas = Arc::new(UiImageAtlas::with_size(64));
    runtime.resources.insert(atlas);
    let mut world = World::new();
    let texture = Some(AssetRef::Asset(badge));
    let image = world.spawn(UiImage { texture });
    run_on_the_frame::<ImageOnGpu>(&mut world, &runtime);
    assert!(stored::<UiImageRect>(&store, badge), "the premise: placed");

    world.lay_sheet();
    world.end_run();
    assert!(world.despawn(image));
    let mut eviction = AssetEviction::new();
    for run in 0..4 {
        run_on_the_frame::<ImageOnGpu>(&mut world, &runtime);
        eviction.tick(&world, &runtime);
        assert!(stored::<UiImageRect>(&store, badge), "maintenance {run}");
    }

    world.press_sheet().expect("a sheet is laid");
    for _ in 0..3 {
        world.end_run();
        run_on_the_frame::<ImageOnGpu>(&mut world, &runtime);
        eviction.tick(&world, &runtime);
    }
    assert!(!stored::<UiImageRect>(&store, badge), "pressed, it goes");
}
