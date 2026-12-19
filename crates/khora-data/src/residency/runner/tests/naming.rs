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

//! What is named: a source named again after its copy was evicted, and the resyncs.

use super::*;

/// **A copy evicted, then named again, is made again the same frame.**
///
/// Its last entity goes and the maintenance evicts the copy; the source
/// stays in the store and does not arrive again. The frame an entity names
/// it again, the changed reference alone brings it back.
#[test]
fn a_copy_evicted_then_named_again_is_made_again_the_same_frame() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let naming = rig.name(oak);
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    let Some(first) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.world.despawn(naming);
    rig.maintenance();
    assert_eq!(rig.branch_copy(oak), None, "the premise: evicted");
    assert_eq!(rig.bench().released(Branch::NAME), vec![first]);

    rig.name(oak);
    rig.frame();
    assert!(
        rig.branch_copy(oak).is_some(),
        "named again, the stored source is made again that frame"
    );
    assert_eq!(rig.bench().attempts_of("oak"), 2, "made once more");
}

/// **A resync makes every named stored source, and drops the copies without a source.**
///
/// The runner's first read of the store is a resync: what is named is made,
/// a stored source nothing names is not. A later resync (more arrivals than
/// the journal keeps) takes off the copy whose source went, and leaves a
/// current copy alone.
#[test]
fn a_resync_makes_every_named_stored_source_and_drops_copies_without_source() {
    let mut rig = Rig::new();
    let [oak, elm, ash, busy] = [
        "branches/oak",
        "branches/elm",
        "branches/ash",
        "branches/busy",
    ]
    .map(AssetUUID::new_v5);
    rig.land_branch(oak, "oak", &[]);
    rig.land_branch(elm, "elm", &[]);
    rig.land_branch(ash, "ash", &[]);
    rig.name(oak);
    rig.name(elm);

    rig.frame();
    let (Some(oak_copy), Some(_)) = (rig.branch_copy(oak), rig.branch_copy(elm)) else {
        panic!("every named stored source is made by the resync");
    };
    assert_eq!(
        rig.branch_copy(ash),
        None,
        "a stored source nothing names is not made by the resync"
    );

    rig.remove_branch(oak);
    rig.overflow_branches(busy);
    rig.frame();

    assert_eq!(
        rig.branch_copy(oak),
        None,
        "a held copy whose source went is dropped by the resync"
    );
    assert_eq!(rig.bench().attempts_of("elm"), 1, "a current copy is kept");
    assert_eq!(rig.branch_copy(ash), None, "still nothing names it");
    rig.maintenance();
    assert_eq!(
        rig.bench().released(Branch::NAME),
        vec![oak_copy],
        "the dropped copy is released at maintenance"
    );
}

/// **A resync makes no copy the eviction freed while nothing named it.**
///
/// The source stays in the store and nothing names it any more: the copy
/// the eviction freed is not made again by a later resync.
#[test]
fn a_resync_makes_no_copy_the_eviction_freed_while_unnamed() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let busy = AssetUUID::new_v5("branches/busy");
    let naming = rig.name(oak);
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    assert!(rig.branch_copy(oak).is_some(), "the premise: made");
    rig.world.despawn(naming);
    rig.maintenance();
    assert_eq!(rig.branch_copy(oak), None, "the premise: evicted");

    rig.overflow_branches(busy);
    rig.frame();

    assert_eq!(
        rig.branch_copy(oak),
        None,
        "a source nothing names is not made again by the resync"
    );
    assert_eq!(rig.bench().attempts_of("oak"), 1, "no make was tried");
}

/// **A copy evicted, then named again by a resource, is made again.**
///
/// A resource names the branch; it goes and the maintenance evicts the copy.
/// The resource comes back naming it: the source, still stored, is made again,
/// though no component was written and nothing arrived.
#[test]
fn a_copy_evicted_then_named_again_by_a_resource_is_made_again() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.runtime
        .resources
        .insert(Grove(vec![AssetRef::Asset(oak)]));
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    let Some(first) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.runtime.resources.remove::<Grove>();
    rig.maintenance();
    assert_eq!(rig.branch_copy(oak), None, "the premise: evicted");
    assert_eq!(rig.bench().released(Branch::NAME), vec![first]);

    rig.runtime
        .resources
        .insert(Grove(vec![AssetRef::Asset(oak)]));
    rig.frames(3);
    assert!(
        rig.branch_copy(oak).is_some(),
        "named again by a resource, the stored source is made again"
    );
}

/// **A stored source nothing named at the resync is made once something names it.**
///
/// The runner's first read is a resync: the stored source nothing names is
/// not made. An entity then names it: its copy is made, though it was never
/// evicted and nothing arrived.
#[test]
fn a_stored_source_nothing_named_at_the_resync_is_made_once_named() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    assert_eq!(rig.branch_copy(oak), None, "the premise: not made unnamed");

    rig.name(oak);
    rig.frames(3);
    assert!(
        rig.branch_copy(oak).is_some(),
        "named after the resync, the stored source is made"
    );
}

/// **What a residency wants by its holders is read through the store's shared named index.**
///
/// A `UiImage` shows one texture; a material names another. The image
/// residency places only the first, and after its run the store's index,
/// read as it stands, names both, the first by `UiImage`: the residency
/// refreshed it to answer.
#[test]
fn named_by_reads_the_index() {
    use khora_core::asset::{kinds, Material, StandardMaterial};
    use khora_core::math::Extent3D;
    use khora_core::renderer::api::resource::{
        CpuTexture, SampleCount, TextureDimension, TextureFormat, TextureUsage,
    };
    use khora_core::renderer::GraphicsDevice;

    use crate::assets::SharedNamedIndex;
    use crate::gpu::tests::device::RecordingDevice;
    use crate::residency::{ImageOnGpu, UiImageRect};
    use crate::ui::{UiImage, UiImageAtlas};

    let badge = AssetUUID::new_v5("textures/badge.png");
    let wall = AssetUUID::new_v5("textures/wall.png");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let store = AssetStore::new();
    let mut runtime = Runtime::default();
    runtime.resources.insert(store.clone());
    runtime
        .resources
        .insert(Arc::new(UiImageAtlas::with_size(64)));
    runtime
        .backends
        .insert(Arc::new(RecordingDevice::default()) as Arc<dyn GraphicsDevice>);
    free_unnamed_at_once(&mut runtime);
    for uuid in [badge, wall] {
        store
            .store::<CpuTexture>()
            .write()
            .expect("the texture store")
            .insert(
                uuid,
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
    }
    store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the material store")
        .insert(
            brick,
            AssetHandle::new(Box::new(StandardMaterial {
                base_color_texture: Some(wall),
                ..Default::default()
            }) as Box<dyn Material>),
        );
    let mut world = World::new();
    world.spawn(UiImage {
        texture: Some(AssetRef::Asset(badge)),
    });
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));

    let observer = Observer::DataSystem(ImageOnGpu::NAME);
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: world.observer_resumes(observer),
        scope: None,
    };
    let tick = world.begin_run();
    (system(ImageOnGpu::NAME).run)(&mut world, &runtime, &mut OutputDeck::new(), ctx);
    world.note_observer_run(observer, tick);
    world.end_run();

    let placed = |uuid: AssetUUID| {
        store
            .store::<UiImageRect>()
            .read()
            .expect("the rect store")
            .get(&uuid)
            .is_some()
    };
    assert!(placed(badge), "the image a `UiImage` shows is placed");
    assert!(!placed(wall), "a texture only a material names is not");
    let shared = store.ledger::<SharedNamedIndex>();
    let named = shared.index.lock_recovered().named();
    assert!(
        named.named_by(&["UiImage"], badge, kinds::TEXTURE),
        "the residency read what `UiImage` names through the store's index"
    );
    assert!(
        named.names(wall, kinds::TEXTURE) && !named.named_by(&["UiImage"], wall, kinds::TEXTURE),
        "the index holds the whole named set, the material's texture named by no `UiImage`"
    );
}
