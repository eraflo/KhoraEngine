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

//! [`UiImages`]: the `image_on_gpu` residency and the maintenance after it,
//! over an atlas of a given size, with the images' copies put in the asset
//! store by hand, and put back by hand when the residency asks for one shed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::ecs::entity::EntityId;
use khora_core::math::dimension::{Extent3D, Origin3D};
use khora_core::math::Vec2;
use khora_core::renderer::api::resource::{CpuTexture, TextureId};
use khora_core::renderer::traits::GraphicsDevice;
use khora_core::Runtime;
use khora_data::assets::Restores;
use khora_data::ecs::{AssetRef, World};
use khora_data::residency::UiImageRect;
use khora_data::ui::components::{UiImage, UiTransform};
use khora_data::ui::UiImageAtlas;
use khora_data::{AssetEviction, AssetStore};
use khora_testkit::{FakeGpu, GpuKind};

use super::{decoded, free_unnamed_at_once, run_system, texels, SIDE, SMALL_ATLAS};

/// The UI images of one test: shown on entities of their own, placed by the
/// `image_on_gpu` residency, their rects released by the eviction at the
/// maintenance that ends each frame.
pub(super) struct UiImages {
    pub(super) store: AssetStore,
    pub(super) device: FakeGpu,
    pub(super) runtime: Runtime,
    pub(super) world: World,
    /// The side of the atlas, in pixels.
    size: u32,
    shown: Vec<(AssetUUID, EntityId)>,
    /// The last copy put in the store under each image, to put back once shed.
    copies: RefCell<HashMap<AssetUUID, AssetHandle<CpuTexture>>>,
}

impl UiImages {
    /// The residency over a [`SMALL_ATLAS`].
    pub(super) fn new() -> Self {
        Self::with_atlas(SMALL_ATLAS)
    }

    /// The residency over an atlas `size` pixels square.
    pub(super) fn with_atlas(size: u32) -> Self {
        let store = AssetStore::new();
        let device = FakeGpu::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime
            .resources
            .insert(Arc::new(UiImageAtlas::with_size(size)));
        runtime
            .resources
            .insert(Arc::new(Mutex::new(AssetEviction::new())));
        free_unnamed_at_once(&mut runtime);
        runtime
            .backends
            .insert(Arc::new(device.clone()) as Arc<dyn GraphicsDevice>);
        Self {
            store,
            device,
            runtime,
            world: World::new(),
            size,
            shown: Vec::new(),
            copies: RefCell::new(HashMap::new()),
        }
    }

    /// Puts a new [`SIDE`]-pixel copy of the image `name` in the asset store,
    /// every pixel byte `fill`; returns its uuid.
    pub(super) fn copy(&self, name: &str, fill: u8) -> AssetUUID {
        self.copy_rect(name, SIDE, SIDE, fill)
    }

    /// Puts a new `width`×`height` copy of the image `name` in the asset
    /// store, every pixel byte `fill`; returns its uuid.
    pub(super) fn copy_rect(&self, name: &str, width: u32, height: u32, fill: u8) -> AssetUUID {
        self.copy_sized(
            name,
            width,
            height,
            vec![fill; (width * height * 4) as usize],
        )
    }

    /// Puts a new `width`×`height` copy of the image `name`, of `pixels`, in
    /// the asset store; returns its uuid.
    pub(super) fn copy_sized(
        &self,
        name: &str,
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> AssetUUID {
        let uuid = AssetUUID::new_v5(name);
        let copy = decoded(width, height, pixels);
        self.store
            .store::<CpuTexture>()
            .write()
            .expect("the texture store")
            .insert(uuid, copy.clone());
        self.copies.borrow_mut().insert(uuid, copy);
        uuid
    }

    /// Shows the [`SIDE`]-pixel image `name`, every pixel byte `fill`, on an
    /// entity of its own; returns its uuid.
    pub(super) fn show(&mut self, name: &str, fill: u8) -> AssetUUID {
        self.show_rect(name, SIDE, SIDE, fill)
    }

    /// Shows the `width`×`height` image `name`, every pixel byte `fill`, on
    /// an entity of its own; returns its uuid.
    pub(super) fn show_rect(&mut self, name: &str, width: u32, height: u32, fill: u8) -> AssetUUID {
        let uuid = self.copy_rect(name, width, height, fill);
        self.name(uuid);
        uuid
    }

    /// Spawns an entity whose `UiImage` names `image`.
    pub(super) fn name(&mut self, image: AssetUUID) -> EntityId {
        let entity = self.world.spawn((
            UiTransform {
                pos: Vec2::new(0.0, 0.0),
                size: Vec2::new(32.0, 32.0),
                z_index: 0,
            },
            UiImage {
                texture: Some(AssetRef::Asset(image)),
            },
        ));
        self.shown.push((image, entity));
        entity
    }

    /// Stops showing `image`: its entity is despawned.
    pub(super) fn hide(&mut self, image: AssetUUID) {
        let at = self
            .shown
            .iter()
            .position(|(uuid, _)| *uuid == image)
            .expect("the image is shown");
        let (_, entity) = self.shown.remove(at);
        assert!(self.world.despawn(entity), "the entity was alive");
    }

    /// The `PreExtract` run of the residency, before the frame's render.
    pub(super) fn run(&mut self) {
        run_system(&mut self.world, &self.runtime, "image_on_gpu");
    }

    /// The maintenance that ends the frame, after its render: the eviction.
    pub(super) fn maintenance(&mut self) {
        run_system(&mut self.world, &self.runtime, "asset_eviction");
    }

    /// The frame's boundary: each image the residency asked back since is
    /// put back under the generation it kept, as the asset resolver does.
    pub(super) fn serve_restores(&self) {
        let copies = self.copies.borrow();
        for (uuid, _) in self.store.ledger::<Restores>().take() {
            if let Some(copy) = copies.get(&uuid) {
                self.store
                    .store::<CpuTexture>()
                    .write()
                    .expect("the texture store")
                    .restore(uuid, copy.clone());
            }
        }
    }

    /// One frame: its boundary, the residency's run, then the maintenance.
    pub(super) fn frame(&mut self) {
        self.serve_restores();
        self.run();
        self.maintenance();
    }

    /// Runs `count` frames.
    pub(super) fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    /// The rect the asset store holds for `image`.
    pub(super) fn rect_of(&self, image: AssetUUID) -> Option<UiImageRect> {
        self.store
            .store::<UiImageRect>()
            .read()
            .expect("the rect store")
            .get(&image)
            .map(|copy| **copy)
    }

    /// How many atlas pages were made: the device makes no other texture.
    pub(super) fn pages_made(&self) -> usize {
        self.device.made_of(GpuKind::Texture).len()
    }

    /// The texture of the live page: the last page made.
    pub(super) fn live_page(&self) -> TextureId {
        let pages = self.device.made_of(GpuKind::Texture);
        TextureId(pages.last().expect("an atlas page was made").id)
    }

    /// Where `copy`'s rect starts in its page, in texels.
    pub(super) fn origin_of(&self, copy: UiImageRect) -> Origin3D {
        Origin3D {
            x: (copy.rect.min.x * self.size as f32).round() as u32,
            y: (copy.rect.min.y * self.size as f32).round() as u32,
            z: 0,
        }
    }

    /// The size of `copy`'s rect, in texels.
    pub(super) fn extent_of(&self, copy: UiImageRect) -> Extent3D {
        Extent3D {
            width: ((copy.rect.max.x - copy.rect.min.x) * self.size as f32).round() as u32,
            height: ((copy.rect.max.y - copy.rect.min.y) * self.size as f32).round() as u32,
            depth_or_array_layers: 1,
        }
    }

    /// Returns whether `image` and `other` both have a rect, on one page.
    pub(super) fn on_one_page(&self, image: AssetUUID, other: AssetUUID) -> bool {
        match (self.rect_of(image), self.rect_of(other)) {
            (Some(image), Some(other)) => image.page == other.page,
            _ => false,
        }
    }

    /// Asserts that `image` is drawn from a rect of the live page, which
    /// holds its pixels, all `fill`.
    pub(super) fn assert_drawn(&self, image: AssetUUID, fill: u8, what: &str) {
        let copy = self
            .rect_of(image)
            .unwrap_or_else(|| panic!("{what}: the image has a rect"));
        let (origin, size) = (self.origin_of(copy), self.extent_of(copy));
        let texels = texels::held(&self.device, self.live_page(), origin, size);
        assert!(!texels.is_empty(), "{what}: its rect is empty");
        assert!(
            texels.iter().all(|byte| *byte == fill),
            "{what}: its rect on the live page holds the pixels {}, not {fill}",
            texels[0]
        );
    }
}
