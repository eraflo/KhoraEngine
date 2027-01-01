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

//! An image whose file is being reloaded: the asset store keeps its copy while
//! the new file decodes, as `asset_reload` serves it, so the atlas draws that
//! copy until the new one lands.

use khora_core::asset::AssetUUID;

use super::ui_images::UiImages;
use super::{uploads_of, SIDE};

/// **An image whose new copy is still being decoded keeps its rect across a
/// rebuild.** While its file reloads the store keeps the copy drawn; a fresh
/// page started in that window carries the rect the image had, its pixels
/// never read again. The new copy, once landed, is drawn when there is room.
#[test]
fn an_image_being_reloaded_keeps_its_rect_across_a_rebuild() {
    let mut images = UiImages::new();
    let a = images.show("ui/a.png", 1);
    let b = images.show("ui/b.png", 2);
    let c = images.show("ui/c.png", 3);
    images.show("ui/d.png", 4);
    images.frame();
    images.assert_drawn(a, 1, "before its file changes");

    // Its file changed: the store keeps its copy until the new one lands.
    images.hide(b);
    images.frame();
    let e = images.show("ui/e.png", 5);
    images.frame();
    assert_eq!(images.pages_made(), 2, "the page was started afresh");
    images.assert_drawn(e, 5, "the image that made the rebuild");
    images.assert_drawn(a, 1, "the image being reloaded, from the copy it had");
    let a_uploads = uploads_of(&images.device, SIDE, SIDE)
        .into_iter()
        .filter(|upload| upload.data.iter().all(|byte| *byte == 1))
        .count();
    assert_eq!(a_uploads, 1, "its pixels are carried, not uploaded again");

    // The new copy lands; an image going away makes room for it.
    images.copy("ui/a.png", 9);
    images.hide(c);
    images.frames(2);
    images.assert_drawn(a, 9, "the image reloaded, from its new copy");
}

/// **A reload while an image is left out starts no page.** A fresh page left
/// one image out; a placed image and the image left out then reload, the
/// store keeping their copies while the new ones decode. Nothing drawn
/// changes: no page is started, nothing is uploaded, the placed image draws
/// what it drew. Its new copy, once landed, is drawn when there is room.
#[test]
fn a_reload_while_images_are_left_out_rebuilds_nothing() {
    let mut images = UiImages::new();
    let a = images.show("ui/a.png", 1);
    let b = images.show("ui/b.png", 2);
    let c = images.show("ui/c.png", 3);
    images.show("ui/d.png", 4);
    images.frame();
    images.hide(b);
    images.frame();
    let e = images.show("ui/e.png", 5);
    let f = images.show("ui/f.png", 6);
    images.frame();
    assert_eq!(images.pages_made(), 2, "the page was started afresh");
    let left_out: Vec<AssetUUID> = [e, f]
        .into_iter()
        .filter(|image| images.rect_of(*image).is_none())
        .collect();
    let [left_out] = left_out[..] else {
        panic!("the premise: one of the two new images is left out, not {left_out:?}");
    };

    // `a` and the image left out reload: the store keeps their copies.
    let uploads = uploads_of(&images.device, SIDE, SIDE).len();
    images.frames(3);
    assert_eq!(
        images.pages_made(),
        2,
        "a reload in flight changes no copy drawn: no fresh page"
    );
    assert_eq!(
        uploads_of(&images.device, SIDE, SIDE).len(),
        uploads,
        "nothing is uploaded while the new copies decode"
    );
    images.assert_drawn(a, 1, "the placed image, from the copy it had");
    assert!(
        images.rect_of(left_out).is_none(),
        "the image left out is still out"
    );

    // `a`'s new copy lands; the image left out and another go away.
    images.copy("ui/a.png", 9);
    images.hide(left_out);
    images.hide(c);
    images.frames(2);
    images.assert_drawn(a, 9, "the placed image, from its new copy");
}
