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

//! The UI instance: one node's or glyph's quad as the GPU reads it, and the
//! node instances of a UI scene.

use khora_core::math::Vec4;
use khora_core::sync::RwLockExt;
use khora_data::residency::UiImageRect;
use khora_data::ui::{UiImageAtlas, UiScene};
use khora_data::AssetStore;

/// One quad as the GPU reads it, laid out as `UiInstance` in `ui.wgsl` and
/// `GlyphInstance` in `ui_text.wgsl`.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct UiInstanceData {
    pub(super) pos: [f32; 2],
    pub(super) size: [f32; 2],
    pub(super) color: [f32; 4],
    pub(super) params: [f32; 4],
    pub(super) uv_min: [f32; 2],
    pub(super) uv_max: [f32; 2],
}

/// Returns one instance per node of `scene`, in the scene's order.
///
/// A node without a colour is white. An image's rect is the one `assets`
/// holds for it on the atlas's live page; an image not placed there, being
/// decoded or refused, draws its box alone.
pub(super) fn instances_of(
    scene: &UiScene,
    atlas: &UiImageAtlas,
    assets: &AssetStore,
) -> Vec<UiInstanceData> {
    let live = atlas.live_page();
    let rects = assets.store::<UiImageRect>();
    let rects = rects.read_recovered();
    scene
        .nodes
        .iter()
        .map(|node| {
            let color = node.color.map(|c| c.0).unwrap_or(Vec4::ONE);
            let radius = node.border.map(|b| b.radius).unwrap_or(0.0);
            let border = node.border.map(|b| b.width.left.max(0.0)).unwrap_or(0.0);
            let texture = node.image.as_ref().and_then(|image| image.texture.as_ref());
            let placed = texture
                .and_then(|texture| rects.get(&texture.uuid()))
                .filter(|copy| Some(copy.page) == live);
            let has_image = if placed.is_some() { 1.0 } else { 0.0 };
            let (uv_min, uv_max) = placed
                .map(|copy| (copy.rect.min.into(), copy.rect.max.into()))
                .unwrap_or(([0.0, 0.0], [1.0, 1.0]));
            UiInstanceData {
                pos: node.pos.into(),
                size: node.size.into(),
                color: color.into(),
                params: [radius, border, has_image, 0.0],
                uv_min,
                uv_max,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{AssetHandle, AssetUUID};
    use khora_core::math::Vec2;
    use khora_core::renderer::api::util::AtlasRect;
    use khora_data::ecs::AssetRef;
    use khora_data::ui::{ExtractedUiNode, UiImage};

    use super::*;

    /// A scene of one node showing `image`.
    fn scene_with(image: Option<UiImage>) -> UiScene {
        UiScene {
            nodes: vec![ExtractedUiNode {
                pos: Vec2::new(0.0, 0.0),
                size: Vec2::new(32.0, 32.0),
                color: None,
                border: None,
                image,
                z_index: 0,
            }],
            texts: Vec::new(),
        }
    }

    #[test]
    fn ui_instances_are_sixty_four_bytes() {
        // Sixteen floats, the stride of `UiInstance` in `ui.wgsl`.
        assert_eq!(std::mem::size_of::<UiInstanceData>(), 64);
    }

    /// **An image naming no texture draws its box alone**: it samples no
    /// atlas, as a node with no image does.
    #[test]
    fn an_image_naming_no_texture_draws_its_box_alone() {
        let (atlas, assets) = (UiImageAtlas::new(), AssetStore::new());
        let boxed = instances_of(&scene_with(None), &atlas, &assets);
        let textureless = instances_of(&scene_with(Some(UiImage::default())), &atlas, &assets);

        assert_eq!(
            textureless[0].params[2], boxed[0].params[2],
            "`UiImage {{ texture: None }}` must not sample the image atlas"
        );
    }

    /// The instance of a node showing `texture`, whose rect is on `page` if any.
    fn instance_of(texture: AssetUUID, atlas: &UiImageAtlas, page: Option<u32>) -> UiInstanceData {
        let assets = AssetStore::new();
        if let Some(page) = page {
            let copy = UiImageRect {
                rect: AtlasRect {
                    min: Vec2::new(0.25, 0.5),
                    max: Vec2::new(0.375, 0.625),
                },
                page,
            };
            assets
                .store::<UiImageRect>()
                .write_recovered()
                .insert(texture, AssetHandle::new(copy));
        }
        let image = UiImage {
            texture: Some(AssetRef::Asset(texture)),
        };
        instances_of(&scene_with(Some(image)), atlas, &assets)[0]
    }

    /// **An image the atlas does not hold draws its box alone.**
    ///
    /// Its file may be being decoded, missing or refused: the page is never
    /// drawn whole into the box.
    #[test]
    fn an_image_the_atlas_does_not_hold_draws_its_box_alone() {
        let texture = AssetUUID::new_v5("not placed yet");
        let instance = instance_of(texture, &UiImageAtlas::new(), None);
        assert_eq!(instance.params[2], 0.0, "no image is sampled");
    }

    /// A rect on a page that is not the live one is no place in the atlas
    /// the lane binds: the box is drawn alone.
    #[test]
    fn an_image_on_a_page_that_is_not_live_draws_its_box_alone() {
        let texture = AssetUUID::new_v5("on another page");
        let atlas = UiImageAtlas::new();
        assert_eq!(atlas.live_page(), None, "the premise: no live page");
        let instance = instance_of(texture, &atlas, Some(0));
        assert_eq!(instance.params[2], 0.0, "no image is sampled");
    }
}
