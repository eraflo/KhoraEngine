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

//! UI assets: the font a `UiText` names and the texture a `UiImage` names are
//! asked for like any reference, land in the store, and are read from it;
//! nothing is attached to the entity.

use std::sync::Mutex;

use khora_core::asset::font::Font;
use khora_core::math::Vec2;
use khora_core::residency::Residency;
use khora_core::sync::LockExt;
use khora_core::ui::text::{
    FontError, FontFamily, ShapeError, ShapeRequest, ShapedText, TextShaper,
};
use khora_data::residency::FontsOnText;
use khora_data::ui::{UiImage, UiText, UiTextLayout, UiTransform};

use super::watched_references::{png, Project};
use super::*;

/// The bytes of a font file; the font decoder keeps them as they are.
// A TrueType file starts with these bytes: the font decoder reads only
// what does.
const FONT_BYTES: &[u8] = b"\0\x01\0\0font file bytes";

/// A `TextShaper` that records the fonts it is given; it knows the built-in
/// face from the start and shapes in every font it was given, in no glyph.
#[derive(Default)]
struct RecordingShaper {
    registered: Mutex<Vec<(AssetUUID, Vec<u8>)>>,
}

impl RecordingShaper {
    /// Every registration, in call order.
    fn registrations(&self) -> Vec<(AssetUUID, Vec<u8>)> {
        self.registered.lock_recovered().clone()
    }
}

impl TextShaper for RecordingShaper {
    fn register_font(&self, id: AssetUUID, data: Arc<[u8]>) -> Result<FontFamily, FontError> {
        self.registered.lock_recovered().push((id, data.to_vec()));
        Ok(FontFamily {
            name: "Recorded".to_owned(),
        })
    }

    // Shapes in every font it was ever given: a release changes nothing these tests read.
    fn unregister_font(&self, _id: AssetUUID, _data: &Arc<[u8]>) {}

    fn shape(&self, request: &ShapeRequest<'_>) -> Result<ShapedText, ShapeError> {
        let known = request.font == Font::BUILT_IN
            || self
                .registered
                .lock_recovered()
                .iter()
                .any(|(id, _)| *id == request.font);
        if !known {
            return Err(ShapeError::UnknownFont(request.font));
        }
        Ok(ShapedText {
            glyphs: Vec::new(),
            size: Vec2::ZERO,
            lines: 1,
        })
    }
}

/// A project of `files` whose runtime also holds a recording shaper.
fn project_with_a_shaper(files: &[(&str, Vec<u8>)]) -> (Project, Arc<RecordingShaper>) {
    let mut project = Project::new(files);
    let shaper = Arc::new(RecordingShaper::default());
    let backend: Arc<dyn TextShaper> = shaper.clone();
    project.runtime.backends.insert(backend);
    (project, shaper)
}

/// Runs frames until nothing more is filed, each followed by the `loading` family's run.
fn settle(project: &Project, world: &mut World) {
    crate::systems::asset_intake::tests::settle(&project.runtime, world, |world| {
        project.frame(world);
    });
}

fn transform() -> UiTransform {
    UiTransform {
        pos: Vec2::new(0.0, 0.0),
        size: Vec2::new(100.0, 20.0),
        z_index: 0,
    }
}

/// A text naming the font asset `font`; `None` for the built-in face.
fn text(font: Option<AssetUUID>) -> UiText {
    UiText {
        content: "Hello".to_owned(),
        font: font.map(AssetRef::Asset),
        ..Default::default()
    }
}

/// An image naming the texture asset `texture`.
fn image(texture: AssetUUID) -> UiImage {
    UiImage {
        texture: Some(AssetRef::Asset(texture)),
    }
}

/// The names of the components `entity` holds, sorted.
fn held(world: &World, entity: EntityId) -> Vec<String> {
    let mut names: Vec<String> = world
        .components()
        .iter()
        .filter(|vtable| world.row(entity, vtable.key).is_some())
        .map(|vtable| vtable.name.to_string())
        .collect();
    names.sort();
    names
}

/// **A text's font is loaded, and the text shaped with it**: the font lands
/// in the store, the shaper is given its file, the text is laid out in it,
/// and the entity is given nothing but its layout.
#[test]
fn a_text_font_is_loaded_and_shaped() {
    let path = "fonts/body.ttf";
    let font = AssetUUID::new_v5(path);
    let (project, shaper) = project_with_a_shaper(&[(path, FONT_BYTES.to_vec())]);
    let mut world = World::new();
    let entity = world.spawn((transform(), text(Some(font))));

    settle(&project, &mut world);
    project.run_system(&mut world, FontsOnText::NAME);
    project.run_system(&mut world, "ui_text_layout");

    let stored = project
        .stored::<Font>(&font)
        .expect("the font lands in the store");
    assert_eq!(stored.data, FONT_BYTES);
    assert_eq!(
        shaper.registrations(),
        vec![(font, FONT_BYTES.to_vec())],
        "the shaper is given the stored font's file"
    );
    assert_eq!(
        world.get::<UiTextLayout>(entity).map(|layout| layout.font),
        Some(font),
        "the text is laid out in its font"
    );
    assert_eq!(
        held(&world, entity),
        vec!["UiText", "UiTextLayout", "UiTransform"],
        "no component is attached but the layout"
    );
}

/// **A text naming no font is shaped in the built-in face**: nothing is
/// asked of the service, nothing is registered with the shaper.
#[test]
fn a_text_without_font_uses_the_built_in_face() {
    let (project, shaper) = project_with_a_shaper(&[]);
    let mut world = World::new();
    let entity = world.spawn((transform(), text(None)));

    for frame in 0..3 {
        assert_eq!(
            project.frame(&mut world).requested,
            0,
            "frame {frame}: the built-in face is asked of no file"
        );
        assert_eq!(project.decode(), 0, "frame {frame}: no decode filed");
    }
    project.run_system(&mut world, "ui_text_layout");

    assert_eq!(
        world.get::<UiTextLayout>(entity).map(|layout| layout.font),
        Some(Font::BUILT_IN),
        "the text is laid out in the built-in face"
    );
    assert!(shaper.registrations().is_empty(), "nothing registered");
}

/// **A UI image's texture is asked for once**, when its row is written: it
/// lands, and the frames after ask for nothing, though the image stays.
#[test]
fn a_ui_image_texture_is_requested_once() {
    let path = "ui/icon.png";
    let texture = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, png(3, 2))]);
    let mut world = World::new();
    world.spawn((transform(), image(texture)));

    assert_eq!(
        project.frame(&mut world).requested,
        1,
        "the written row asks for its texture"
    );
    assert_eq!(project.decode(), 1, "the texture is filed for decoding");
    project.frame(&mut world);

    let stored = project
        .stored::<CpuTexture>(&texture)
        .expect("the texture lands in the store");
    assert_eq!((stored.size.width, stored.size.height), (3, 2));
    for frame in 0..10 {
        assert_eq!(
            project.frame(&mut world),
            Resolved::default(),
            "frame {frame}: no row read, nothing asked"
        );
        assert_eq!(project.decode(), 0, "frame {frame}: no request filed");
    }
}

/// **Texts naming one font share one decode** and one copy in the store.
#[test]
fn texts_naming_one_font_share_one_decode() {
    let path = "fonts/body.ttf";
    let font = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, FONT_BYTES.to_vec())]);
    let mut world = World::new();
    world.spawn((transform(), text(Some(font))));
    world.spawn((transform(), text(Some(font))));
    watch::<Font>(&project.store);

    project.frame(&mut world);
    assert_eq!(project.decode(), 1, "the font is decoded once");
    settle(&project, &mut world);

    assert_eq!(
        arrived::<Font>(&project.store),
        vec![Arrival {
            uuid: font,
            kind: ArrivalKind::Landed,
        }],
        "one copy, landed once"
    );
}

/// **A text renamed to another font has that font loaded**, and a text
/// renamed to the built-in face asks for nothing.
#[test]
fn a_text_renamed_to_another_font_has_it_loaded() {
    let (title, body) = ("fonts/title.ttf", "fonts/body.ttf");
    let (title_id, body_id) = (AssetUUID::new_v5(title), AssetUUID::new_v5(body));
    let project = Project::new(&[
        (title, b"\0\x01\0\0title bytes".to_vec()),
        (body, b"\0\x01\0\0body bytes".to_vec()),
    ]);
    let mut world = World::new();
    let entity = world.spawn((transform(), text(None)));
    settle(&project, &mut world);

    for (font, bytes) in [
        (title_id, b"\0\x01\0\0title bytes".as_slice()),
        (body_id, b"\0\x01\0\0body bytes".as_slice()),
    ] {
        world.get_mut::<UiText>(entity).expect("a text").font = Some(AssetRef::Asset(font));
        settle(&project, &mut world);
        assert_eq!(
            project.stored::<Font>(&font).map(|copy| copy.data.clone()),
            Some(bytes.to_vec()),
            "the font the text now names lands"
        );
    }

    world.get_mut::<UiText>(entity).expect("a text").font = None;
    assert_eq!(
        project.frame(&mut world).requested,
        0,
        "the built-in face is asked of no file"
    );
    assert_eq!(project.decode(), 0);
}

/// **A UI image that fails to decode is not decoded again on every frame.**
#[test]
fn a_ui_image_that_fails_to_decode_is_not_decoded_again_every_frame() {
    let path = "ui/broken.png";
    let texture = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, b"not an image".to_vec())]);
    let mut world = World::new();
    world.spawn((transform(), image(texture)));

    project.frame(&mut world);
    assert_eq!(project.decode(), 1, "the image is filed once");
    for frame in 0..10 {
        project.frame(&mut world);
        assert_eq!(project.decode(), 0, "frame {frame}: the failure is kept");
    }
    assert!(
        project.stored::<CpuTexture>(&texture).is_none(),
        "undecodable bytes give no texture"
    );
}

/// **A text font that fails to load is not decoded again on every frame.**
#[test]
fn a_text_font_that_fails_to_load_is_not_decoded_again_every_frame() {
    let path = "fonts/gone.ttf";
    let font = AssetUUID::new_v5(path);
    let project = Project::new(&[(path, FONT_BYTES.to_vec())]);
    // The font is indexed, then its file disappears.
    std::fs::remove_file(project.dir.path().join(path)).expect("remove the font file");
    let mut world = World::new();
    world.spawn((transform(), text(Some(font))));

    project.frame(&mut world);
    assert_eq!(project.decode(), 1, "the font is filed once");
    for frame in 0..10 {
        project.frame(&mut world);
        assert_eq!(project.decode(), 0, "frame {frame}: the failure is kept");
    }
    assert!(
        project.stored::<Font>(&font).is_none(),
        "a missing font lands nothing"
    );
}
