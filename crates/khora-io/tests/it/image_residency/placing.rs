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

//! Placing an image: once, again when its copy is replaced, only for what a
//! `UiImage` names, and never for an image larger than the atlas.

use khora_core::asset::{AssetHandle, Material, StandardMaterial};
use khora_core::math::Vec2;
use khora_data::ecs::AssetRef;
use khora_data::residency::UiImageRect;
use khora_data::ui::components::{UiImage, UiTransform};
use khora_data::EnvironmentMap;

use super::ui_images::UiImages;
use super::{uploads_of, SIDE, SMALL_ATLAS};

/// The side of the atlas the default `UiImageAtlas` makes.
const DEFAULT_ATLAS: u32 = 2048;

/// **An image the atlas refuses does not take the room of the ones that
/// fit.** A placed UI image whose file is replaced by one too big for the
/// atlas keeps its last good rect, and the residency tries the big copy again
/// every frame. Those refusals must cost the atlas nothing: an image that
/// fits, shown a while later, is still placed.
#[test]
fn a_refused_image_leaves_the_atlas_room_for_the_next() {
    let mut images = UiImages::with_atlas(DEFAULT_ATLAS);
    let badge = images.show_rect("ui/badge.png", 2, 2, 255);
    images.frame();
    assert!(images.rect_of(badge).is_some(), "the badge is placed");

    // The badge's file is saved again, far bigger than the atlas.
    images.copy_sized("ui/badge.png", 4096, 4096, Vec::new());
    images.frames(1100);
    assert!(
        images.rect_of(badge).is_some(),
        "the refused badge keeps its last good rect"
    );

    let icon = images.show_rect("ui/icon.png", 2, 2, 1);
    images.frame();
    assert!(
        images.rect_of(icon).is_some(),
        "a 2×2 icon still fits an atlas that holds one 2×2 badge"
    );
}

/// **A changed image is drawn from its new rect.** Once the engine's copy of
/// a placed image is replaced, the rect the UI lane reads is the one the new
/// pixels were uploaded to, not the old one.
#[test]
fn a_replaced_image_moves_to_its_new_rect() {
    let mut images = UiImages::with_atlas(DEFAULT_ATLAS);
    let badge = images.show_rect("ui/badge.png", 2, 2, 255);
    images.frame();
    let first = images.rect_of(badge).expect("the badge is placed");

    images.copy_rect("ui/badge.png", 2, 2, 7);
    images.frames(2);
    let second = images.rect_of(badge).expect("the badge is still placed");
    assert_ne!(first, second, "the new pixels sit in a new rect");
    assert_eq!(
        uploads_of(&images.device, 2, 2).len(),
        2,
        "the replaced copy is uploaded once, not every frame"
    );
    images.assert_drawn(badge, 7, "the replaced image");
}

/// **Replacing an image again and again never fills the atlas.** Each copy of
/// a shown image is placed beside the last; the rect of the copy it replaced
/// is released at the maintenance, so a page out of room is started afresh
/// with the image in use, and every new copy is drawn.
#[test]
fn replacing_an_image_again_and_again_never_fills_the_atlas() {
    let mut images = UiImages::new();
    let badge = images.show("ui/badge.png", 1);
    images.frame();
    images.assert_drawn(badge, 1, "the first copy");

    for fill in 2..=21 {
        images.copy("ui/badge.png", fill);
        images.frame();
        images.assert_drawn(badge, fill, &format!("copy {fill}"));
    }
}

/// **An image naming no texture places nothing**: beside an image naming one,
/// which is drawn, it uploads nothing of its own and the atlas holds the
/// other alone.
#[test]
fn an_image_naming_no_texture_places_nothing() {
    let mut images = UiImages::new();
    images.world.spawn((
        UiTransform {
            pos: Vec2::new(0.0, 0.0),
            size: Vec2::new(32.0, 32.0),
            z_index: 0,
        },
        UiImage::default(),
    ));
    images.frame();
    assert!(
        uploads_of(&images.device, SIDE, SIDE).is_empty(),
        "an image naming no texture uploads nothing"
    );

    let badge = images.show("ui/badge.png", 7);
    images.frame();

    images.assert_drawn(badge, 7, "the image naming a texture");
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        1,
        "one upload, the named image's"
    );
}

/// **A run with nothing changed reads no `UiImage`.** The residency follows
/// what the `UiImage`s named since its last run and the copies that landed;
/// it does not poll every image each frame. So a rect the store lost behind
/// its back is not placed again while nothing changes, as a poll would; once
/// the image's `UiImage` is written again, it is, its pixels shed since the
/// upload asked back first.
#[test]
fn an_unchanged_image_set_reads_no_ui_image() {
    let mut images = UiImages::new();
    let badge = images.copy("ui/badge.png", 1);
    let shown = images.name(badge);
    let icon = images.show("ui/icon.png", 2);
    images.frame();
    images.assert_drawn(badge, 1, "the premise: the badge is placed");
    images.assert_drawn(icon, 2, "the premise: the icon is placed");

    images
        .store
        .store::<UiImageRect>()
        .write()
        .expect("the rect store")
        .remove(&badge);
    images.frames(3);
    assert!(
        images.rect_of(badge).is_none(),
        "no run read the unchanged `UiImage`s: the lost rect is not placed again"
    );
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        2,
        "nothing is uploaded while nothing changes"
    );

    *images
        .world
        .get_mut::<UiImage>(shown)
        .expect("the badge's entity shows an image") = UiImage {
        texture: Some(AssetRef::Asset(badge)),
    };
    // One frame asks the shed pixels back; the next boundary restores them.
    images.frames(2);
    images.assert_drawn(badge, 1, "the badge, named again");
}

/// **A material's texture never lands in the atlas.** A texture a material
/// names, or the environment map, is wanted by the GPU, not by the UI: the
/// atlas places only what a `UiImage` names, beside them.
#[test]
fn a_material_texture_never_lands_in_the_atlas() {
    let mut images = UiImages::new();
    let painted = images.copy("textures/brick.png", 1);
    let sky = images.copy("textures/sky.png", 2);
    let brick = khora_core::asset::AssetUUID::new_v5("materials/brick");
    let material: Box<dyn Material> = Box::new(StandardMaterial {
        base_color_texture: Some(painted),
        ..Default::default()
    });
    images
        .store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the material store")
        .insert(brick, AssetHandle::new(material));
    images
        .world
        .spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
    images
        .runtime
        .resources
        .insert(EnvironmentMap::from_asset(sky));
    let badge = images.show("ui/badge.png", 3);

    images.frames(3);

    images.assert_drawn(badge, 3, "the image a `UiImage` names");
    assert!(
        images.rect_of(painted).is_none(),
        "a texture a material names gets no rect"
    );
    assert!(
        images.rect_of(sky).is_none(),
        "the environment map gets no rect"
    );
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        1,
        "the badge alone is uploaded to the atlas"
    );
}

/// **An image no `UiImage` names is evicted.** Its rect is released at the
/// maintenance, and counted as waste on its page: the next image that finds
/// no room starts a fresh page.
#[test]
fn an_image_no_ui_names_is_evicted() {
    let mut images = UiImages::new();
    let a = images.show("ui/a.png", 1);
    for (name, fill) in [("ui/b.png", 2), ("ui/c.png", 3), ("ui/d.png", 4)] {
        images.show(name, fill);
    }
    images.frame();

    images.hide(a);
    images.frame();
    assert!(
        images.rect_of(a).is_none(),
        "the rect of an image no `UiImage` names is released"
    );

    let e = images.show("ui/e.png", 5);
    images.frame();
    assert_eq!(
        images.pages_made(),
        2,
        "the released rect is waste: the full page is started afresh"
    );
    images.assert_drawn(e, 5, "the image that found no room");
}

/// **An image larger than the atlas is refused, not short of room.** A page
/// holding waste is started afresh for an image that finds no room on it,
/// never for one no page could hold.
#[test]
fn a_too_large_image_is_refused_not_short_of_room() {
    let mut images = UiImages::new();
    let a = images.show("ui/a.png", 1);
    for (name, fill) in [("ui/b.png", 2), ("ui/c.png", 3), ("ui/d.png", 4)] {
        images.show(name, fill);
    }
    images.frame();
    images.hide(a);
    images.frame();

    let huge = images.copy_sized("ui/huge.png", SMALL_ATLAS * 2, SMALL_ATLAS * 2, Vec::new());
    images.name(huge);
    images.frames(3);
    assert_eq!(
        images.pages_made(),
        1,
        "no fresh page for an image no page could hold"
    );
    assert!(images.rect_of(huge).is_none(), "the huge one is refused");

    let e = images.show("ui/e.png", 5);
    images.frame();
    assert_eq!(
        images.pages_made(),
        2,
        "the control: an image short of room starts a fresh page"
    );
    images.assert_drawn(e, 5, "the image short of room, on the fresh page");
}
