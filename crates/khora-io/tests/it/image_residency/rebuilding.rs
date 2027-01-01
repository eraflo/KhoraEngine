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

//! A full page started afresh: only when it holds rects released since, the
//! rects still wanted carried onto the new page by a copy on the device, the
//! old page destroyed at the maintenance that releases its last rect.

use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::renderer::api::resource::{TextureId, TextureUsage};
use khora_data::assets::LivenessConfig;
use khora_data::ui::UiImageAtlas;
use khora_testkit::{FakeGpu, GpuKind, GpuObject};

use super::ui_images::UiImages;
use super::{uploads_of, SIDE, SMALL_ATLAS};

/// Shows `a` to `d`, which fill a [`SMALL_ATLAS`] page, and runs a frame; returns their uuids.
fn a_full_page(images: &mut UiImages) -> [AssetUUID; 4] {
    let shown = [
        ("ui/a.png", 1),
        ("ui/b.png", 2),
        ("ui/c.png", 3),
        ("ui/d.png", 4),
    ]
    .map(|(name, fill)| images.show(name, fill));
    images.frame();
    shown
}

/// The uuids of the images [`a_badge_left_out_by_a_rebuild`] shows.
struct LeftOut {
    x: AssetUUID,
    filler: AssetUUID,
    badge: AssetUUID,
    e: AssetUUID,
}

/// Leaves the badge's last good copy out of a rebuild, the frame's
/// maintenance not run yet.
///
/// Two strips, a filler and the badge are placed one frame after the other;
/// the badge's new file is larger than the atlas, so its last good copy
/// (pixels 4) is drawn. One strip goes; a fifth image finds no room left. The
/// fresh page takes the strip and the filler, carried in the order they were
/// made, on its first row, a row as tall as the filler: no row is left for
/// the badge's last good copy, and the fifth image takes the one left.
fn a_badge_left_out_by_a_rebuild(images: &mut UiImages) -> LeftOut {
    let x = images.show_rect("ui/x.png", SIDE, 2, 1);
    images.frame();
    let y = images.show_rect("ui/y.png", SIDE, 2, 2);
    images.frame();
    let filler = images.show_rect("ui/filler.png", SIDE, 30, 3);
    images.frame();
    let badge = images.show_rect("ui/badge.png", SIDE, 30, 4);
    images.frame();
    images.copy_sized("ui/badge.png", SMALL_ATLAS * 2, SMALL_ATLAS * 2, Vec::new());
    images.frame();
    images.assert_drawn(badge, 4, "the premise: the badge's last good copy");

    images.hide(y);
    images.frame();
    let e = images.show("ui/e.png", 5);
    images.run();
    assert_eq!(
        images.pages_made(),
        2,
        "the premise: the page was started afresh"
    );
    LeftOut {
        x,
        filler,
        badge,
        e,
    }
}

/// Returns whether `image` has a rect on the live page, the one the UI lane draws from.
fn on_the_live_page(images: &UiImages, image: AssetUUID) -> bool {
    let live = images
        .runtime
        .resources
        .get::<Arc<UiImageAtlas>>()
        .and_then(|atlas| atlas.live_page());
    live.is_some() && images.rect_of(image).map(|copy| copy.page) == live
}

/// Shows `a`, `x`, `b` and `c`, one frame after the other, which fill a
/// [`SMALL_ATLAS`] page two by two; hides `b`; returns `a`, `x` and `c`.
fn a_page_with_room_lost(images: &mut UiImages) -> [AssetUUID; 3] {
    let a = images.show("ui/a.png", 1);
    images.frame();
    let x = images.show("ui/x.png", 2);
    images.frame();
    let b = images.show("ui/b.png", 3);
    images.frame();
    let c = images.show("ui/c.png", 4);
    images.frame();
    images.hide(b);
    images.frame();
    [a, x, c]
}

/// Returns the first view `device` made of `texture`.
fn view_of(device: &FakeGpu, texture: TextureId) -> usize {
    let views = device.made_of(GpuKind::TextureView);
    let view = views.iter().find(
        |view| matches!(view.object, GpuObject::TextureView { texture: of, .. } if of == texture),
    );
    view.unwrap_or_else(|| panic!("no view of {texture:?} was made"))
        .id
}

/// **An image the full page had no room for fits once the images hidden are
/// released.** The page holds four images, three of which are then hidden; a
/// fifth, shown next, is placed on a page started afresh with the image still
/// in use, and the hidden ones keep no rect.
#[test]
fn an_image_that_did_not_fit_fits_once_a_rebuild_drops_the_unused_ones() {
    let mut images = UiImages::new();
    let [a, b, c, d] = a_full_page(&mut images);
    for (image, fill) in [(a, 1), (b, 2), (c, 3), (d, 4)] {
        images.assert_drawn(image, fill, "an image of the full page");
    }

    images.hide(a);
    images.hide(b);
    images.hide(c);
    let e = images.show("ui/e.png", 5);
    images.frames(2);

    images.assert_drawn(e, 5, "the image the full page refused");
    images.assert_drawn(d, 4, "the image still shown");
    for hidden in [a, b, c] {
        assert!(
            images.rect_of(hidden).is_none(),
            "an image no longer shown keeps no rect"
        );
    }
}

/// **The images in use keep drawing, at their new rects, after a rebuild.**
/// A page started afresh holds each image in use at a rect of its own; the
/// old page and its view live through the frame's render, and are destroyed
/// at the maintenance after it.
#[test]
fn images_in_use_keep_drawing_at_their_new_rects_after_a_rebuild() {
    let mut images = UiImages::new();
    let [a, b, c, d] = a_full_page(&mut images);
    let old_texture = images.live_page();
    let old_view = view_of(&images.device, old_texture);
    images.hide(a);
    images.frame();

    let e = images.show("ui/e.png", 5);
    images.run();

    assert_eq!(images.pages_made(), 2, "the full page was started afresh");
    let texture = images.live_page();
    assert_ne!(texture, old_texture, "the fresh page is a new texture");
    assert_ne!(
        view_of(&images.device, texture),
        old_view,
        "with a new view, which the UI lane binds"
    );
    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "the old page lives through the frame's render"
    );
    let mut rects = Vec::new();
    for (image, fill) in [(b, 2), (c, 3), (d, 4), (e, 5)] {
        images.assert_drawn(image, fill, "an image in use after the rebuild");
        let rect = images.rect_of(image).expect("placed");
        assert!(!rects.contains(&rect), "each image at a rect of its own");
        rects.push(rect);
    }
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE)
            .last()
            .map(|upload| upload.texture),
        Some(texture),
        "the image that found no room is uploaded into the fresh page"
    );

    images.maintenance();
    assert_eq!(
        images.device.destroyed_of(GpuKind::Texture),
        vec![old_texture.0],
        "the old page is destroyed at the maintenance"
    );
    assert_eq!(
        images.device.destroyed_of(GpuKind::TextureView),
        vec![old_view],
        "and its view"
    );
}

/// **A full page is started afresh once a run, however many images it
/// refuses**, and not again while every image in use stays: an image left
/// out waits until one in use goes away, then is placed.
#[test]
fn a_full_atlas_is_rebuilt_once_a_run_however_many_images_it_refuses() {
    let mut images = UiImages::new();
    let [a, b, _, _] = a_full_page(&mut images);
    images.hide(a);
    images.frame();
    assert_eq!(images.pages_made(), 1, "one page made");

    let waiting = [("ui/e.png", 5), ("ui/f.png", 6), ("ui/g.png", 7)]
        .map(|(name, fill)| (images.show(name, fill), fill));
    images.frame();
    assert_eq!(
        images.pages_made(),
        2,
        "three images refused in one run start one fresh page"
    );
    let placed = |images: &UiImages| -> Vec<(AssetUUID, u8)> {
        waiting
            .into_iter()
            .filter(|(image, _)| images.rect_of(*image).is_some())
            .collect()
    };
    assert_eq!(
        placed(&images).len(),
        1,
        "the room of the image gone takes one of the new ones, the others are left out"
    );

    images.frames(3);
    assert_eq!(
        images.pages_made(),
        2,
        "no fresh page while every image in use stays"
    );

    images.hide(b);
    images.frames(2);
    assert_eq!(
        images.pages_made(),
        3,
        "an image in use going away starts a page for those left out"
    );
    let placed = placed(&images);
    assert_eq!(
        placed.len(),
        2,
        "the room of the image gone takes one of those left out"
    );
    for (image, fill) in placed {
        images.assert_drawn(image, fill, "an image left out, once there is room");
    }
}

/// **A refused copy keeps its last good one drawn across a rebuild.** An image
/// whose new copy is larger than the atlas keeps the copy it last had
/// placed; the fresh page holds that copy, so the image is not lost.
#[test]
fn a_refused_copy_keeps_its_last_good_one_drawn_across_a_rebuild() {
    let mut images = UiImages::new();
    let [badge, b, _, _] = a_full_page(&mut images);

    images.copy_sized("ui/a.png", SMALL_ATLAS * 2, SMALL_ATLAS * 2, Vec::new());
    images.frame();
    images.assert_drawn(badge, 1, "the last good copy, before the rebuild");

    images.hide(b);
    let e = images.show("ui/e.png", 5);
    images.frames(2);
    assert_eq!(images.pages_made(), 2, "the page was started afresh");
    images.assert_drawn(badge, 1, "the last good copy, after the rebuild");
    images.assert_drawn(e, 5, "the image that made the rebuild");
}

/// **An image larger than the atlas rebuilds nothing**: no fresh page could
/// make room for it, so the images in use keep their rects in the same
/// texture.
#[test]
fn an_image_larger_than_the_atlas_rebuilds_nothing() {
    let mut images = UiImages::new();
    let [a, _, _, _] = a_full_page(&mut images);

    let huge = images.copy_sized("ui/huge.png", SMALL_ATLAS * 2, SMALL_ATLAS * 2, Vec::new());
    images.name(huge);
    images.frames(3);
    assert_eq!(images.pages_made(), 1, "no fresh page");
    assert!(images.rect_of(huge).is_none(), "the huge one is refused");
    images.assert_drawn(a, 1, "an image in use");
}

/// **A last good copy left out by a rebuild is placed once there is room.**
/// It is left out only when the copies carried before it fill the fresh page;
/// once the image that filled it goes away, the next fresh page carries the
/// last good copy, its pixels unchanged.
#[test]
fn a_last_good_copy_left_out_by_a_rebuild_is_placed_once_there_is_room() {
    let mut images = UiImages::new();
    let LeftOut {
        x,
        filler,
        badge,
        e,
    } = a_badge_left_out_by_a_rebuild(&mut images);
    images.maintenance();
    images.assert_drawn(e, 5, "the image that made the rebuild");
    images.assert_drawn(x, 1, "a strip carried");
    images.assert_drawn(filler, 3, "the filler carried");
    assert!(
        !images.on_one_page(badge, e),
        "the badge's last good copy is left out of the fresh page"
    );

    images.hide(filler);
    images.frames(3);
    images.assert_drawn(badge, 4, "the last good copy, once the filler is gone");
    images.assert_drawn(e, 5, "the image that made the first rebuild");
}

/// **A rebuild carries each rect by a copy on the device.** The images still
/// in use are copied from the old page to the fresh one, each from its old
/// rect to its new; none is uploaded again, and every page is made so it can
/// be copied from.
#[test]
fn a_rebuild_carries_each_rect_by_a_gpu_copy() {
    let mut images = UiImages::new();
    let [a, b, c, d] = a_full_page(&mut images);
    let old_page = images.live_page();
    let old_rects = [b, c, d].map(|image| images.rect_of(image).expect("placed"));
    images.hide(a);
    images.frame();

    let e = images.show("ui/e.png", 5);
    images.frame();

    assert_eq!(images.pages_made(), 2, "the premise: a fresh page");
    let new_page = images.live_page();
    let copies = images.device.copies();
    assert_eq!(copies.len(), 3, "one copy per image carried: {copies:?}");
    for (image, old) in [b, c, d].into_iter().zip(old_rects) {
        let new = images.rect_of(image).expect("carried");
        let carried = copies.iter().any(|copy| {
            copy.source == old_page
                && copy.source_origin == images.origin_of(old)
                && copy.destination == new_page
                && copy.destination_origin == images.origin_of(new)
                && copy.size == images.extent_of(old)
        });
        assert!(
            carried,
            "the image is copied from its old rect to its new: {copies:?}"
        );
    }
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        5,
        "the carried images are not uploaded again: only the new one is"
    );
    for (image, fill) in [(b, 2), (c, 3), (d, 4), (e, 5)] {
        images.assert_drawn(image, fill, "an image on the fresh page");
    }
    for page in images.device.made_of(GpuKind::Texture) {
        assert!(
            matches!(page.object, GpuObject::Texture { usage, .. } if usage.contains(TextureUsage::COPY_SRC)),
            "every page can be copied from: {page:?}"
        );
    }
}

/// **A rebuild keeps a last good copy whose new file is too large.** Its old
/// pixels are carried to the fresh page, never read again from a source; the
/// new file, which no page could hold, stays refused.
#[test]
fn a_rebuild_keeps_a_last_good_copy_whose_new_file_is_too_large() {
    let mut images = UiImages::new();
    let [badge, b, _, _] = a_full_page(&mut images);
    images.copy_sized("ui/a.png", SMALL_ATLAS * 2, SMALL_ATLAS * 2, Vec::new());
    images.frame();
    images.hide(b);
    images.frame();

    images.show("ui/e.png", 5);
    images.frame();
    assert_eq!(images.pages_made(), 2, "the premise: a fresh page");
    images.assert_drawn(badge, 1, "the last good copy, carried");
    let badge_uploads = uploads_of(&images.device, SIDE, SIDE)
        .into_iter()
        .filter(|upload| upload.data.iter().all(|byte| *byte == 1))
        .count();
    assert_eq!(
        badge_uploads, 1,
        "its pixels are uploaded once, never again"
    );

    images.frames(3);
    images.assert_drawn(badge, 1, "the too-large file stays refused");
    assert!(
        uploads_of(&images.device, SMALL_ATLAS * 2, SMALL_ATLAS * 2).is_empty(),
        "the too-large file is never uploaded"
    );
    assert_eq!(images.pages_made(), 2, "and starts no page");
}

/// **A full page is freed at the maintenance, not at `PreExtract`.** The old
/// page lives through the frame's render, then while a rect left on it is
/// held: it is destroyed at the maintenance that releases its last rect.
#[test]
fn a_full_atlas_page_is_freed_at_maintenance_not_at_pre_extract() {
    let mut images = UiImages::new();
    let LeftOut { badge, .. } = a_badge_left_out_by_a_rebuild(&mut images);
    let first_page = images.device.made_of(GpuKind::Texture)[0].id;
    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "nothing is destroyed at `PreExtract`"
    );

    images.maintenance();
    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "the old page holds the badge's last good rect: it lives"
    );

    images.hide(badge);
    images.run();
    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "nothing is destroyed at `PreExtract`"
    );
    images.maintenance();
    assert_eq!(
        images.device.destroyed_of(GpuKind::Texture),
        vec![first_page],
        "its last rect released, the old page is destroyed"
    );
    assert_eq!(
        images.device.destroyed_of(GpuKind::TextureView),
        vec![view_of(&images.device, TextureId(first_page))],
        "with its view"
    );
}

/// **A page full of wanted rects is not started afresh again.** It holds no
/// rect released since: a fresh page would give no room. The image that
/// finds none waits, and is placed once a rect is released.
#[test]
fn a_page_full_of_wanted_rects_is_not_rebuilt_again() {
    let mut images = UiImages::new();
    let [a, _, _, _] = a_full_page(&mut images);

    let e = images.show("ui/e.png", 5);
    images.frames(5);
    assert_eq!(
        images.pages_made(),
        1,
        "no fresh page for a page of wanted rects"
    );
    assert!(images.rect_of(e).is_none(), "the image waits");
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        4,
        "the waiting image is not uploaded"
    );

    images.hide(a);
    images.frames(2);
    assert_eq!(images.pages_made(), 2, "a rect released: one fresh page");
    images.assert_drawn(e, 5, "the waiting image");
}

/// **A released rect makes room for a waiting image.** One image of a full
/// page is hidden: its rect is released at the maintenance, and the image
/// waiting for room is placed by the next fresh page, beside the others.
#[test]
fn a_released_rect_makes_room_for_a_waiting_image() {
    let mut images = UiImages::new();
    let [a, b, c, d] = a_full_page(&mut images);
    let e = images.show("ui/e.png", 5);
    images.frame();
    assert!(images.rect_of(e).is_none(), "the premise: the image waits");

    images.hide(c);
    images.frames(2);
    images.assert_drawn(e, 5, "the waiting image");
    for (image, fill) in [(a, 1), (b, 2), (d, 4)] {
        images.assert_drawn(image, fill, "an image still shown");
    }
    assert!(
        images.rect_of(c).is_none(),
        "the hidden image keeps no rect"
    );
}

/// **An image whose new file starts a rebuild is drawn from that file once
/// the fresh page has room for it.** Its copy is about to be replaced, so
/// the fresh page owes it no place: the image still in use and the new file
/// fit there together, and the new file is drawn.
#[test]
fn an_image_whose_new_file_starts_a_rebuild_is_placed_by_it() {
    let mut images = UiImages::new();
    let a = images.show("ui/a.png", 1);
    images.frame();
    let x = images.show("ui/x.png", 2);
    images.frame();
    let b = images.show("ui/b.png", 3);
    images.frame();
    let c = images.show("ui/c.png", 4);
    images.frame();
    images.hide(b);
    images.frame();

    // A strip as wide as an empty page: it fits beside nothing but a row of
    // its own, which `a` and `c` leave free on a fresh page.
    images.copy_rect("ui/x.png", SMALL_ATLAS - 4, SIDE, 6);
    images.frames(3);

    assert_eq!(images.pages_made(), 2, "the premise: one fresh page");
    images.assert_drawn(a, 1, "an image still in use");
    images.assert_drawn(c, 4, "an image still in use");
    let strip = images.rect_of(x).expect("the image has a rect");
    assert_eq!(
        images.extent_of(strip).width,
        SMALL_ATLAS - 4,
        "the image is drawn from its new file, not the copy it had"
    );
    images.assert_drawn(x, 6, "the image, from its new file");
}

/// **An image whose new file finds no room keeps its last good copy drawn,
/// ahead of an image shown in the same frame.**
///
/// The image's new file starts a rebuild and does not fit the fresh page.
/// Its last good copy is carried as any copy in use is, before the room left
/// goes to an image shown this frame, which waits.
#[test]
fn a_last_good_copy_whose_new_file_finds_no_room_keeps_its_place_over_a_new_image() {
    let mut images = UiImages::new();
    let [a, x, c] = a_page_with_room_lost(&mut images);

    // A column as tall as an empty page: it fits beside one image of the
    // first row only.
    images.copy_rect("ui/x.png", SIDE + 2, SMALL_ATLAS - 4, 6);
    // A strip as wide as an empty page, filed after the column.
    let strip = images.show_rect("ui/strip.png", SMALL_ATLAS - 4, SIDE, 5);
    images.frame();

    assert_eq!(images.pages_made(), 2, "the premise: one fresh page");
    images.assert_drawn(a, 1, "an image still in use");
    images.assert_drawn(c, 4, "an image still in use");
    assert!(
        on_the_live_page(&images, x),
        "the image whose new file found no room keeps a rect on the live page"
    );
    images.assert_drawn(x, 2, "its last good copy");
    assert!(
        !on_the_live_page(&images, strip),
        "the image shown this frame waits for room"
    );
}

/// **A rebuild started for a copy left out carries it after its new file.**
///
/// A last good copy is left out of a rebuild; its file then changes, and an
/// image in use goes. The next rebuild must not give the stale copy the room
/// the new file needs: the new file is drawn.
#[test]
fn a_rebuild_for_a_copy_left_out_places_its_new_file_first() {
    let mut images = UiImages::new();
    let LeftOut {
        x, filler, badge, ..
    } = a_badge_left_out_by_a_rebuild(&mut images);
    images.maintenance();
    assert!(
        !on_the_live_page(&images, badge),
        "the premise: the badge's last good copy is left out"
    );

    // A strip that fits a row of its own under one row of images, and no
    // row beside the badge's last good copy.
    images.copy_rect("ui/badge.png", SMALL_ATLAS - 4, SIDE + 2, 7);
    images.hide(filler);
    images.frames(4);

    images.assert_drawn(x, 1, "a strip still in use");
    assert!(
        on_the_live_page(&images, badge),
        "the badge has a rect on the live page"
    );
    images.assert_drawn(badge, 7, "the badge, from its new file");
}

/// **The old page goes once an image whose new file started the rebuild is
/// drawn from it.**
///
/// The image's copy on the old page is replaced by the new file, not
/// carried; at the maintenance, with the copies carried, it is given back
/// and the old page is destroyed with its view.
#[test]
fn the_old_page_goes_once_the_image_whose_new_file_started_the_rebuild_is_placed() {
    let mut images = UiImages::new();
    let [_, x, _] = a_page_with_room_lost(&mut images);
    let old_page = images.live_page();

    // A strip as wide as an empty page: a row of its own on the fresh page.
    images.copy_rect("ui/x.png", SMALL_ATLAS - 4, SIDE, 6);
    images.run();
    assert_eq!(images.pages_made(), 2, "the premise: one fresh page");
    images.assert_drawn(x, 6, "the premise: the image, from its new file");
    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "the old page lives through the frame's render"
    );

    images.maintenance();
    assert_eq!(
        images.device.destroyed_of(GpuKind::Texture),
        vec![old_page.0],
        "the old page is destroyed at the maintenance"
    );
    assert_eq!(
        images.device.destroyed_of(GpuKind::TextureView),
        vec![view_of(&images.device, old_page)],
        "with its view"
    );
}

/// **An image whose new file starts a rebuild and still finds no room keeps
/// its last good copy drawn.**
///
/// The fresh page has no room for the new file: the copy the image had is
/// carried at the end of the run, drawn in the same frame, and the new file
/// is tried again on the frames after.
#[test]
fn an_image_whose_new_file_finds_no_room_after_its_rebuild_keeps_its_last_good_copy() {
    let mut images = UiImages::new();
    let [a, x, c] = a_page_with_room_lost(&mut images);

    // A column as tall as an empty page: it fits beside one image of the
    // first row only.
    images.copy_rect("ui/x.png", SIDE + 2, SMALL_ATLAS - 4, 6);
    images.run();

    assert_eq!(images.pages_made(), 2, "the premise: one fresh page");
    images.assert_drawn(a, 1, "an image still in use");
    images.assert_drawn(c, 4, "an image still in use");
    assert!(
        on_the_live_page(&images, x),
        "the image keeps a rect on the live page in the frame of the rebuild"
    );
    images.assert_drawn(x, 2, "its last good copy");

    images.maintenance();
    images.frames(3);
    assert_eq!(images.pages_made(), 2, "no other page while nothing goes");
    images.assert_drawn(x, 2, "its last good copy, on the frames after");
    assert_eq!(
        images.device.destroyed_of(GpuKind::Texture).len(),
        1,
        "the old page is destroyed once its last copy is carried"
    );
}

/// **An image shown on a full page is drawn while the hidden images sleep.**
///
/// The page holds four images, three of which are then hidden; a fifth is
/// shown. The hidden images sleep under the default liveness, far from freed:
/// how long a copy sleeps decides when memory is given back, never what is
/// drawn, so the fifth image is drawn within a few frames all the same.
#[test]
fn an_image_shown_on_a_full_page_is_drawn_while_the_hidden_ones_sleep() {
    let mut images = UiImages::new();
    images.runtime.resources.insert(LivenessConfig::default());
    let [a, b, c, d] = a_full_page(&mut images);

    images.hide(a);
    images.hide(b);
    images.hide(c);
    let e = images.show("ui/e.png", 5);
    images.frames(3);

    assert!(
        images.rect_of(e).is_some(),
        "the image shown has a rect, though the hidden ones still sleep"
    );
    images.assert_drawn(e, 5, "the image the full page refused");
    images.assert_drawn(d, 4, "the image still shown");
}

/// **A retired page is freed at the maintenance, even when a full page frees the images asleep.**
///
/// The badge's last good rect is left on the old page, and taken off once the
/// badge is hidden; a strip is hidden too, and sleeps. Images shown next find
/// the live page full, and the strip asleep is freed to make room: the old
/// page loses its last rect in `PreExtract`, but is destroyed only at the
/// maintenance after the render.
#[test]
fn a_retired_page_freed_to_make_room_is_destroyed_at_maintenance() {
    let mut images = UiImages::new();
    let LeftOut { x, badge, .. } = a_badge_left_out_by_a_rebuild(&mut images);
    images.runtime.resources.insert(LivenessConfig::default());
    images.maintenance();
    let first_page = images.device.made_of(GpuKind::Texture)[0].id;
    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "the premise: the old page holds the badge's last good rect"
    );

    images.hide(badge);
    images.hide(x);
    images.show("ui/f.png", 6);
    images.show("ui/g.png", 7);
    images.show("ui/h.png", 8);
    images.run();

    assert!(
        images.device.destroyed_of(GpuKind::Texture).is_empty(),
        "nothing is destroyed at `PreExtract`"
    );
    images.maintenance();
    assert!(
        images
            .device
            .destroyed_of(GpuKind::Texture)
            .contains(&first_page),
        "its last rect released, the old page is destroyed at the maintenance"
    );
}

/// **An image hidden then shown again while it sleeps keeps its rect.**
///
/// Hidden, the image sleeps under the default liveness; shown again two
/// frames later (a hide undone), it is drawn from the rect it had, never
/// uploaded again.
#[test]
fn an_image_shown_again_while_it_sleeps_keeps_its_rect() {
    let mut images = UiImages::new();
    images.runtime.resources.insert(LivenessConfig::default());
    let a = images.show("ui/a.png", 1);
    images.frame();
    let Some(rect) = images.rect_of(a) else {
        panic!("the premise: the image is placed");
    };

    images.hide(a);
    images.frames(2);
    images.name(a);
    images.frames(2);

    assert_eq!(images.rect_of(a), Some(rect), "the image keeps its rect");
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        1,
        "the image is uploaded once"
    );
    images.assert_drawn(a, 1, "the image shown again");
}
