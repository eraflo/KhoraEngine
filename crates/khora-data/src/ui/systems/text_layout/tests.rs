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

//! The `ui_text_layout` `DataSystem`, run after the font residency against a
//! shaper that records what it is asked (what is shaped, when, and with what
//! it is registered) and the asset store its fonts land in.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::font::Font;
use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::math::Vec2;
use khora_core::residency::Residency;
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::ui::text::{
    FontError, FontFamily, ShapeError, ShapeRequest, ShapedGlyph, ShapedText, TextShaper,
};
use khora_core::Runtime;

use super::ui_text_layout;
use crate::assets::ARRIVALS_KEPT;
use crate::ecs::{
    AssetRef, ComponentKey, DataSystemRegistration, Observer, SystemContext, Tick, TickPhase, World,
};
use crate::residency::FontsOnText;
use crate::ui::{UiText, UiTextLayout, UiTransform};
use crate::AssetStore;

/// A font asset the tests load.
const BODY: AssetUUID = AssetUUID::from_bytes(*b"khora:test:body!");
/// A second font asset.
const TITLE: AssetUUID = AssetUUID::from_bytes(*b"khora:test:title");
/// A font asset whose file the shaper cannot read.
const BROKEN: AssetUUID = AssetUUID::from_bytes(*b"khora:test:broke");

/// Data the fake shaper refuses to register, as a real one refuses bytes that
/// are not a font file.
const UNREADABLE: &[u8] = b"not a font";

/// One `shape` call, as the shaper received it.
#[derive(Debug, Clone, PartialEq)]
struct Request {
    text: String,
    font: AssetUUID,
    size_px: f32,
    max_width: Option<f32>,
}

/// A `TextShaper` that records every call.
///
/// It knows `Font::BUILT_IN` from the start, as the real backends do, and every
/// font registered with readable data after; it refuses to shape in any other
/// font. A refused registration keeps the file already there, and a release
/// takes a font off only when it is the file held, the same `Arc`.
struct FakeShaper {
    registered: Mutex<Vec<(AssetUUID, Vec<u8>)>>,
    shaped: Mutex<Vec<Request>>,
    known: Mutex<HashMap<AssetUUID, Arc<[u8]>>>,
}

impl FakeShaper {
    fn new() -> Self {
        Self {
            registered: Mutex::new(Vec::new()),
            shaped: Mutex::new(Vec::new()),
            known: Mutex::new(HashMap::from([(
                Font::BUILT_IN,
                Arc::from(&b"built in"[..]),
            )])),
        }
    }

    /// Every registration, in call order.
    fn registrations(&self) -> Vec<(AssetUUID, Vec<u8>)> {
        self.registered.lock_recovered().clone()
    }

    /// Every shaping request, in call order.
    fn requests(&self) -> Vec<Request> {
        self.shaped.lock_recovered().clone()
    }
}

impl TextShaper for FakeShaper {
    fn register_font(&self, id: AssetUUID, data: Arc<[u8]>) -> Result<FontFamily, FontError> {
        self.registered.lock_recovered().push((id, data.to_vec()));
        if &*data == UNREADABLE {
            return Err(FontError::Unreadable);
        }
        self.known.lock_recovered().insert(id, data);
        Ok(FontFamily {
            name: "Fake".to_owned(),
        })
    }

    fn unregister_font(&self, id: AssetUUID, data: &Arc<[u8]>) {
        let mut known = self.known.lock_recovered();
        if known.get(&id).is_some_and(|file| Arc::ptr_eq(file, data)) {
            known.remove(&id);
        }
    }

    fn shape(&self, request: &ShapeRequest<'_>) -> Result<ShapedText, ShapeError> {
        self.shaped.lock_recovered().push(Request {
            text: request.text.to_owned(),
            font: request.font,
            size_px: request.size_px,
            max_width: request.max_width,
        });
        if !self.known.lock_recovered().contains_key(&request.font) {
            return Err(ShapeError::UnknownFont(request.font));
        }
        Ok(fake_shape(request.text, request.size_px))
    }
}

/// What the fake shaper returns: one glyph per character but `'\n'`.
///
/// Its id is the character's code, half an em wide, on a baseline one em below
/// its line's top.
fn fake_shape(text: &str, size_px: f32) -> ShapedText {
    let mut glyphs = Vec::new();
    let mut widest = 0usize;
    let lines: Vec<&str> = text.split('\n').collect();
    for (line, chars) in lines.iter().enumerate() {
        widest = widest.max(chars.chars().count());
        for (column, c) in chars.chars().enumerate() {
            glyphs.push(ShapedGlyph {
                id: c as u16,
                x: column as f32 * size_px * 0.5,
                y: (line + 1) as f32 * size_px,
            });
        }
    }
    ShapedText {
        glyphs,
        size: Vec2::new(widest as f32 * size_px * 0.5, lines.len() as f32 * size_px),
        lines: lines.len(),
    }
}

/// A world, a runtime holding the fake shaper and an asset store, and the
/// system's last-seen tick: each `run` is one run of the font residency then
/// of the system, as the runner makes them, each handed the tick of its
/// previous run.
struct Scene {
    world: World,
    runtime: Runtime,
    shaper: Arc<FakeShaper>,
    store: AssetStore,
    last_seen: Tick,
}

impl Scene {
    /// A scene whose runtime holds the fake shaper and the store.
    fn new() -> Self {
        let mut scene = Self::without_a_shaper();
        let backend: Arc<dyn TextShaper> = scene.shaper.clone();
        scene.runtime.backends.insert(backend);
        scene
    }

    /// A scene whose runtime holds the store and no shaper.
    fn without_a_shaper() -> Self {
        let store = AssetStore::new();
        let mut runtime = Runtime::new();
        runtime.resources.insert(store.clone());
        Self {
            world: World::new(),
            runtime,
            shaper: Arc::new(FakeShaper::new()),
            store,
            last_seen: Tick(0),
        }
    }

    /// Spawns a placed text in `font`, `None` for the built-in face.
    fn text(&mut self, content: &str, font: Option<AssetUUID>, size: f32) -> EntityId {
        self.world
            .spawn((UiTransform::default(), text(content, font, size)))
    }

    /// Puts a font of `data` in the store under `uuid`: it lands, or replaces
    /// the copy there.
    fn font(&self, uuid: AssetUUID, data: &[u8]) {
        self.store
            .store::<Font>()
            .write_recovered()
            .insert(uuid, font_copy(data));
    }

    /// Takes the font `uuid` out of the store.
    fn drop_font(&self, uuid: AssetUUID) {
        assert!(
            self.store
                .store::<Font>()
                .write_recovered()
                .remove(&uuid)
                .is_some(),
            "the store held {uuid}"
        );
    }

    /// Names `font` as `entity`'s font, `None` for the built-in face.
    fn set_font(&mut self, entity: EntityId, font: Option<AssetUUID>) {
        self.world.get_mut::<UiText>(entity).expect("a text").font = font.map(AssetRef::Asset);
    }

    /// One run of the font residency, then one of the system, in the tick's order.
    fn run(&mut self) {
        self.run_fonts();
        self.run_layout();
    }

    /// One run of the font residency, which makes the copies the system shapes with.
    fn run_fonts(&mut self) {
        let observer = Observer::DataSystem(FontsOnText::NAME);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let residency = inventory::iter::<DataSystemRegistration>
            .into_iter()
            .find(|registration| registration.name == FontsOnText::NAME)
            .unwrap_or_else(|| panic!("`{}` is registered", FontsOnText::NAME));
        let tick = self.world.begin_run();
        (residency.run)(&mut self.world, &self.runtime, &mut OutputDeck::new(), ctx);
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
    }

    /// One run of the system alone.
    fn run_layout(&mut self) {
        let tick = self.world.begin_run();
        ui_text_layout(
            &mut self.world,
            &self.runtime,
            &mut OutputDeck::new(),
            SystemContext {
                since: self.last_seen,
                resumed: false,
                scope: None,
            },
        );
        self.world.end_run();
        self.last_seen = tick;
    }

    fn layout(&self, entity: EntityId) -> Option<UiTextLayout> {
        self.world.get::<UiTextLayout>(entity).cloned()
    }

    /// The shaping requests made after the first `from`.
    fn requests_since(&self, from: usize) -> Vec<Request> {
        self.shaper.requests()[from..].to_vec()
    }

    /// The registrations made after the first `from`.
    fn registrations_since(&self, from: usize) -> Vec<(AssetUUID, Vec<u8>)> {
        self.shaper.registrations()[from..].to_vec()
    }
}

fn text(content: &str, font: Option<AssetUUID>, size: f32) -> UiText {
    UiText {
        content: content.to_owned(),
        font: font.map(AssetRef::Asset),
        size,
        ..Default::default()
    }
}

/// A copy of a font whose file is `data`.
fn font_copy(data: &[u8]) -> AssetHandle<Font> {
    AssetHandle::new(Font {
        name: "Body".to_owned(),
        data: data.to_vec(),
    })
}

fn request(content: &str, font: AssetUUID, size_px: f32) -> Request {
    Request {
        text: content.to_owned(),
        font,
        size_px,
        max_width: None,
    }
}

// --- shaped once ---

/// **A text is shaped once.** Its first run lays it out; later runs where
/// nothing was written ask the shaper nothing.
#[test]
fn a_text_is_shaped_once_and_not_again_when_nothing_changed() {
    let mut scene = Scene::new();
    let entity = scene.text("Hello", None, 16.0);

    scene.run();
    assert!(scene.layout(entity).is_some(), "laid out on its first run");
    assert_eq!(
        scene.shaper.requests(),
        vec![request("Hello", Font::BUILT_IN, 16.0)],
        "shaped once, unwrapped"
    );

    scene.run();
    scene.run();
    assert_eq!(
        scene.shaper.requests().len(),
        1,
        "nothing changed, nothing reshaped: {:?}",
        scene.shaper.requests()
    );
    assert!(scene.layout(entity).is_some(), "the layout stays");
}

/// **The layout is what the shaper returned**, with the font and size it was
/// shaped in.
#[test]
fn the_layout_holds_what_the_shaper_returned() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let entity = scene.text("ab\ncde", Some(BODY), 20.0);

    scene.run();

    let expected = fake_shape("ab\ncde", 20.0);
    let layout = scene.layout(entity).expect("laid out");
    assert_eq!(layout.font, BODY);
    assert_eq!(layout.size_px, 20.0);
    assert_eq!(layout.glyphs, expected.glyphs);
    assert_eq!(layout.size, expected.size);
    assert_eq!(layout.lines, 2);
    assert_eq!(
        scene.shaper.requests(),
        vec![request("ab\ncde", BODY, 20.0)],
        "the text's content, font and size, with no width to wrap at"
    );
}

// --- edits reshape the edited text alone ---

/// **Editing a text's content reshapes it alone.** The other text is not
/// asked for again, and its layout is what it was.
#[test]
fn editing_a_text_s_content_reshapes_it_alone() {
    let mut scene = Scene::new();
    let edited = scene.text("before", None, 16.0);
    let other = scene.text("other", None, 16.0);
    scene.run();
    let other_layout = scene.layout(other).expect("laid out");
    let from = scene.shaper.requests().len();

    scene
        .world
        .get_mut::<UiText>(edited)
        .expect("a text")
        .content = "after!".to_owned();
    scene.run();

    assert_eq!(
        scene.requests_since(from),
        vec![request("after!", Font::BUILT_IN, 16.0)],
        "the edited text alone is reshaped"
    );
    assert_eq!(
        scene.layout(edited).expect("laid out").glyphs,
        fake_shape("after!", 16.0).glyphs,
        "its layout is the new content's"
    );
    assert_eq!(
        scene.layout(other),
        Some(other_layout),
        "the other untouched"
    );
}

/// **Editing a text's size reshapes it alone**, at the new size.
#[test]
fn editing_a_text_s_size_reshapes_it_alone() {
    let mut scene = Scene::new();
    let edited = scene.text("grow", None, 16.0);
    let other = scene.text("stay", None, 16.0);
    scene.run();
    let other_layout = scene.layout(other).expect("laid out");
    let from = scene.shaper.requests().len();

    scene.world.get_mut::<UiText>(edited).expect("a text").size = 32.0;
    scene.run();

    assert_eq!(
        scene.requests_since(from),
        vec![request("grow", Font::BUILT_IN, 32.0)]
    );
    let layout = scene.layout(edited).expect("laid out");
    assert_eq!(layout.size_px, 32.0);
    assert_eq!(layout.size, fake_shape("grow", 32.0).size);
    assert_eq!(
        scene.layout(other),
        Some(other_layout),
        "the other untouched"
    );
}

/// **Editing a text's font reshapes it alone**, once, in the new font the
/// store holds.
#[test]
fn editing_a_text_s_font_reshapes_it_alone() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let edited = scene.text("restyle", None, 16.0);
    let other = scene.text("stay", None, 16.0);
    scene.run();
    let other_layout = scene.layout(other).expect("laid out");
    let from = scene.shaper.requests().len();

    scene.set_font(edited, Some(BODY));
    scene.run();

    assert_eq!(
        scene.requests_since(from),
        vec![request("restyle", BODY, 16.0)],
        "the edited text alone, once, in its new font"
    );
    assert_eq!(scene.layout(edited).expect("laid out").font, BODY);
    assert_eq!(
        scene.layout(other),
        Some(other_layout),
        "the other untouched"
    );
}

/// **A text renamed to the built-in face is shaped in it**, whatever font it
/// named before.
#[test]
fn a_text_renamed_to_the_built_in_face_is_shaped_in_it() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let entity = scene.text("plain", Some(BODY), 16.0);
    scene.run();
    assert_eq!(scene.layout(entity).expect("laid out").font, BODY);

    scene.set_font(entity, None);
    scene.run();

    assert_eq!(scene.layout(entity).expect("laid out").font, Font::BUILT_IN);
}

// --- the font ---

/// **A text naming no font is shaped in the built-in face**, with nothing
/// stored and nothing registered: every shaper knows it from its construction.
#[test]
fn a_text_naming_no_font_shapes_in_the_built_in_face() {
    let mut scene = Scene::new();
    let entity = scene.text("Built in", None, 16.0);

    scene.run();

    let layout = scene.layout(entity).expect("laid out with nothing stored");
    assert_eq!(layout.font, Font::BUILT_IN);
    assert!(
        scene.shaper.registrations().is_empty(),
        "nothing to register: {:?}",
        scene.shaper.registrations()
    );
}

/// **A text whose font the store lacks has no layout.**
#[test]
fn a_text_whose_font_is_not_stored_has_no_layout() {
    let mut scene = Scene::new();
    let entity = scene.text("Waiting", Some(BODY), 16.0);

    scene.run();

    assert_eq!(scene.layout(entity), None);
}

/// **A text in a stored font is laid out without any component of its
/// own**: the store's copy is the one every text naming the font shapes with.
#[test]
fn a_text_in_a_stored_font_is_laid_out_with_no_component_attached() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let entity = scene.text("Stored", Some(BODY), 16.0);

    scene.run();

    assert_eq!(scene.layout(entity).expect("laid out").font, BODY);
    let mut held: Vec<String> = scene
        .world
        .components()
        .iter()
        .filter(|vtable| scene.world.row(entity, vtable.key).is_some())
        .map(|vtable| vtable.name.to_string())
        .collect();
    held.sort();
    assert_eq!(
        held,
        vec!["UiText", "UiTextLayout", "UiTransform"],
        "the text holds its layout and what it was spawned with"
    );
}

/// **When its font lands, a later run shapes the text**, registering the
/// font first.
#[test]
fn a_text_waiting_for_its_font_is_shaped_when_the_font_lands() {
    let mut scene = Scene::new();
    let entity = scene.text("Waiting", Some(BODY), 16.0);
    scene.run();
    scene.run();
    assert_eq!(scene.layout(entity), None, "nothing until the font lands");

    scene.font(BODY, b"body v1");
    scene.run();

    let layout = scene.layout(entity).expect("laid out once the font landed");
    assert_eq!(layout.font, BODY);
    assert_eq!(
        scene.shaper.registrations(),
        vec![(BODY, b"body v1".to_vec())],
        "the font was registered with the stored copy's data"
    );
}

/// **A text switched to a font the store lacks has no layout until it
/// lands**: its layout in the former font is not kept.
#[test]
fn a_text_switched_to_a_font_not_stored_has_no_layout_until_it_lands() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let entity = scene.text("Switch", Some(BODY), 16.0);
    scene.run();
    assert!(scene.layout(entity).is_some());

    scene.set_font(entity, Some(TITLE));
    scene.run();
    assert_eq!(
        scene.layout(entity),
        None,
        "the BODY copy does not lay out a TITLE text"
    );

    scene.font(TITLE, b"title v1");
    scene.run();
    assert_eq!(scene.layout(entity).expect("laid out").font, TITLE);
}

/// **Two texts sharing a font register it once in a run**, and a later run
/// where nothing changed does not register it again.
#[test]
fn two_texts_sharing_a_font_register_it_once_in_a_run() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let first = scene.text("First", Some(BODY), 16.0);
    let second = scene.text("Second", Some(BODY), 16.0);

    scene.run();

    assert_eq!(
        scene.shaper.registrations(),
        vec![(BODY, b"body v1".to_vec())],
        "once per font, whatever the number of texts"
    );
    assert!(scene.layout(first).is_some());
    assert!(scene.layout(second).is_some());

    scene.run();
    assert_eq!(scene.shaper.registrations().len(), 1, "not again");
}

/// **A font reloaded reshapes its texts.**
///
/// Its copy replaced in the store, the next run registers the new data once
/// and reshapes the texts in that font, and no other.
#[test]
fn a_font_reloaded_reshapes_its_texts() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let first = scene.text("First", Some(BODY), 16.0);
    let second = scene.text("Second", Some(BODY), 16.0);
    let unrelated = scene.text("Unrelated", None, 16.0);
    scene.run();
    let registered = scene.shaper.registrations().len();
    let shaped = scene.shaper.requests().len();

    scene.font(BODY, b"body v2");
    scene.run();

    assert_eq!(
        scene.registrations_since(registered),
        vec![(BODY, b"body v2".to_vec())],
        "the new data, registered once"
    );
    let mut reshaped: Vec<String> = scene
        .requests_since(shaped)
        .into_iter()
        .map(|request| {
            assert_eq!(request.font, BODY);
            request.text
        })
        .collect();
    reshaped.sort();
    assert_eq!(
        reshaped,
        vec!["First".to_owned(), "Second".to_owned()],
        "both texts in the font, and not the unrelated one"
    );
    assert!(scene.layout(first).is_some());
    assert!(scene.layout(second).is_some());
    assert!(scene.layout(unrelated).is_some());
}

// --- losing the text or the font ---

/// **Removing a text removes its layout, and nothing else.**
#[test]
fn removing_a_text_removes_its_layout_and_nothing_else() {
    let mut scene = Scene::new();
    let removed = scene.text("Gone", None, 16.0);
    let kept = scene.text("Kept", None, 16.0);
    scene.run();
    let kept_layout = scene.layout(kept).expect("laid out");

    scene
        .world
        .remove_component::<UiText>(removed)
        .expect("the text is removed");
    scene.run();

    assert_eq!(scene.layout(removed), None, "no text, no layout");
    assert!(
        scene.world.get::<UiTransform>(removed).is_some(),
        "the entity keeps what is not the text's"
    );
    assert_eq!(scene.layout(kept), Some(kept_layout), "the other untouched");
}

/// **A font gone from the store unshapes its texts**: they lose their
/// layout and keep their text; a text in another font keeps its layout.
#[test]
fn a_font_gone_unshapes_its_texts() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let first = scene.text("First", Some(BODY), 16.0);
    let second = scene.text("Second", Some(BODY), 16.0);
    let unrelated = scene.text("Unrelated", None, 16.0);
    scene.run();
    assert!(scene.layout(first).is_some(), "the premise: laid out");
    let unrelated_layout = scene.layout(unrelated).expect("laid out");

    scene.drop_font(BODY);
    scene.run();

    assert_eq!(scene.layout(first), None, "the first text is unshaped");
    assert_eq!(scene.layout(second), None, "the second text is unshaped");
    assert!(scene.world.get::<UiText>(first).is_some(), "the text stays");
    assert_eq!(
        scene.layout(unrelated),
        Some(unrelated_layout),
        "a text in another font is untouched"
    );
}

/// **A font gone then back reshapes its texts**: they lose their layout
/// while the store lacks it, and get it back once it lands again.
#[test]
fn a_font_gone_then_back_reshapes_its_texts() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let entity = scene.text("Back", Some(BODY), 16.0);
    scene.run();
    assert!(scene.layout(entity).is_some(), "the premise: laid out");

    scene.drop_font(BODY);
    scene.run();
    assert_eq!(scene.layout(entity), None, "unshaped while gone");

    let registered = scene.shaper.registrations().len();
    scene.font(BODY, b"body v1");
    scene.run();

    assert_eq!(
        scene.layout(entity).expect("laid out again").font,
        BODY,
        "the text gets its layout back"
    );
    assert_eq!(
        scene.registrations_since(registered),
        vec![(BODY, b"body v1".to_vec())],
        "the font that landed again is registered again"
    );
}

/// **A run that lost arrivals registers every stored font.**
///
/// More fonts land between two runs than the store's journal keeps: the
/// system reads a resync and treats every stored font as arrived, so a text
/// waiting for one of them is laid out.
#[test]
fn a_run_that_lost_arrivals_registers_every_stored_font() {
    let mut scene = Scene::new();
    let entity = scene.text("Waiting", Some(BODY), 16.0);
    scene.run();
    assert_eq!(scene.layout(entity), None, "the premise: waiting");

    scene.font(BODY, b"body v1");
    for i in 0..ARRIVALS_KEPT {
        scene.font(
            AssetUUID::new_v5(&format!("fonts/filler-{i}.ttf")),
            b"filler",
        );
    }
    scene.run();

    assert!(
        scene
            .shaper
            .registrations()
            .contains(&(BODY, b"body v1".to_vec())),
        "the font whose landing was lost is registered"
    );
    assert_eq!(scene.layout(entity).expect("laid out").font, BODY);
}

// --- no shaper, a refusing shaper ---

/// **Without a shaper the system does nothing**, and panics on nothing.
#[test]
fn without_a_shaper_the_system_does_nothing() {
    let mut scene = Scene::without_a_shaper();
    scene.font(BODY, b"body v1");
    let built_in = scene.text("Built in", None, 16.0);
    let loaded = scene.text("Loaded", Some(BODY), 16.0);

    scene.run();
    scene.run();

    assert_eq!(scene.layout(built_in), None);
    assert_eq!(scene.layout(loaded), None);
}

/// **A text in a refused font is never shaped.**
///
/// A font the shaper cannot read has no copy, so its text has no layout; no
/// run, the first or the ones after, asks the shaper to shape it.
#[test]
fn a_text_in_a_refused_font_is_never_shaped() {
    let mut scene = Scene::new();
    scene.font(BROKEN, UNREADABLE);
    let entity = scene.text("Broken", Some(BROKEN), 16.0);

    scene.run();
    assert_eq!(scene.layout(entity), None, "refused, so no layout");
    assert!(
        scene
            .shaper
            .registrations()
            .contains(&(BROKEN, UNREADABLE.to_vec())),
        "the font was offered to the shaper"
    );

    for _ in 0..5 {
        scene.run();
    }
    assert_eq!(
        scene.shaper.requests(),
        vec![],
        "a text in a font with no copy is not shaped"
    );
    assert_eq!(scene.layout(entity), None);
}

/// **A stored font shapes nothing until its copy is made.**
///
/// The system shapes with the font residency's copies, not the store's
/// fonts: run alone, before the residency made the copy, it registers nothing
/// and leaves the text without a layout.
#[test]
fn a_stored_font_shapes_nothing_until_its_copy_is_made() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    let entity = scene.text("Waiting", Some(BODY), 16.0);

    scene.run_layout();

    assert_eq!(scene.layout(entity), None, "no copy, no layout");
    assert_eq!(
        scene.shaper.registrations(),
        vec![],
        "the system registers no font"
    );
    assert_eq!(scene.shaper.requests(), vec![], "nothing shaped");

    scene.run();
    assert_eq!(
        scene
            .layout(entity)
            .expect("laid out once its copy is made")
            .font,
        BODY
    );
}

/// **A refused reshape leaves no layout**: the text's old layout, from a font
/// it has stopped using, is removed rather than kept.
#[test]
fn a_refused_reshape_removes_the_old_layout() {
    let mut scene = Scene::new();
    let entity = scene.text("Was fine", None, 16.0);
    scene.run();
    assert!(scene.layout(entity).is_some());

    scene.font(BROKEN, UNREADABLE);
    scene.set_font(entity, Some(BROKEN));
    scene.run();

    assert_eq!(scene.layout(entity), None);
}

// --- the registration ---

/// **Registered in `PreExtract`, after the asset resolver and the font
/// residency, observing the text alone.**
///
/// The fonts it shapes with are read from the arrivals of the residency's
/// copies, not from a component: `UiText` is the one component it reads
/// `Changed` of.
#[test]
fn the_registration_runs_in_pre_extract_after_the_asset_resolver_observing_the_text() {
    let registration = inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|registration| registration.name == "ui_text_layout")
        .expect("a DataSystem named `ui_text_layout` is registered");

    assert_eq!(registration.phase, TickPhase::PreExtract);
    assert!(
        registration.runs_after.contains(&"asset_resolver"),
        "after the asset resolver: {:?}",
        registration.runs_after
    );
    assert!(
        registration.runs_after.contains(&FontsOnText::NAME),
        "after the font residency, whose copies it shapes with: {:?}",
        registration.runs_after
    );
    let observed: Vec<ComponentKey> = registration.observes.iter().map(|key| key()).collect();
    assert_eq!(
        observed,
        vec![ComponentKey::of::<UiText>()],
        "observes UiText, and nothing else"
    );
}

// --- a font registered again ---

/// **A font registered again reshapes every text laid out in it.**
///
/// The shaper holds one font per id, so registering new data under an id
/// changes the font of every text naming it, not only of a text spawned in
/// the run its new copy landed in. Their layouts were made from data the
/// shaper has dropped, and the glyph ids in them name glyphs of the former
/// file.
#[test]
fn a_font_registered_again_reshapes_every_text_laid_out_in_it() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    scene.text("First", Some(BODY), 16.0);
    scene.text("Second", Some(BODY), 16.0);
    scene.run();
    let shaped = scene.shaper.requests().len();

    scene.font(BODY, b"body v2");
    scene.text("Third", Some(BODY), 16.0);
    scene.run();

    assert_eq!(
        scene.shaper.registrations().last(),
        Some(&(BODY, b"body v2".to_vec())),
        "the shaper now holds the new data under BODY"
    );
    let mut reshaped: Vec<String> = scene
        .requests_since(shaped)
        .into_iter()
        .map(|request| request.text)
        .collect();
    reshaped.sort();
    assert_eq!(
        reshaped,
        vec!["First".to_owned(), "Second".to_owned(), "Third".to_owned()],
        "every text in BODY is laid out in what BODY now is, once"
    );
}

/// **A refused font lays its text out once a readable copy replaces it**:
/// the refusal is not remembered past the copy that caused it.
#[test]
fn a_refused_font_lays_its_text_out_once_a_readable_copy_replaces_it() {
    let mut scene = Scene::new();
    scene.font(BROKEN, UNREADABLE);
    let entity = scene.text("Fixed", Some(BROKEN), 16.0);
    scene.run();
    assert_eq!(scene.layout(entity), None, "refused first");

    scene.font(BROKEN, b"broken, fixed");
    scene.run();

    assert_eq!(
        scene.layout(entity).expect("laid out once readable").font,
        BROKEN
    );
}

// --- order and moves ---

/// **Laying texts out keeps them in the order they were spawned.**
///
/// Attaching a layout moves the entity's Ui row to another page, so the order
/// the layouts are attached in becomes the order every Ui query reads those
/// entities in — and the UI flow's sort by `z_index` is stable, so texts of
/// equal `z_index` are drawn in it. That order must not depend on a hash seed:
/// the same world must lay out, and draw, the same way every time.
#[test]
fn laying_texts_out_keeps_them_in_the_order_they_were_spawned() {
    for _ in 0..4 {
        let mut scene = Scene::new();
        let spawned: Vec<EntityId> = (0..32)
            .map(|i| scene.text(&format!("text {i}"), None, 16.0))
            .collect();

        scene.run();

        let read: Vec<EntityId> = scene
            .world
            .query::<(EntityId, &UiText, &UiTextLayout)>()
            .map(|(entity, ..)| entity)
            .collect();
        assert_eq!(read, spawned, "the Ui rows are read in spawn order");
    }
}

/// **An edit is seen though the text moved page before the run.**
///
/// Gaining another Ui component between the edit and the run moves the text's
/// row, and the row carries its edit with it.
#[test]
fn an_edit_is_seen_though_the_text_moved_page_before_the_run() {
    let mut scene = Scene::new();
    let entity = scene.text("before", None, 16.0);
    scene.run();
    let from = scene.shaper.requests().len();

    scene
        .world
        .get_mut::<UiText>(entity)
        .expect("a text")
        .content = "after".to_owned();
    scene
        .world
        .add_component(entity, crate::ui::UiColor::default())
        .expect("the colour attaches");
    scene.run();

    assert_eq!(
        scene.requests_since(from),
        vec![request("after", Font::BUILT_IN, 16.0)]
    );
    assert_eq!(
        scene.layout(entity).expect("laid out").glyphs,
        fake_shape("after", 16.0).glyphs
    );
}

// --- persistence ---

/// **A layout is never saved**: it is `Derived`, made again from the text
/// whenever a world holds one, so neither a scene nor a game save keeps it.
#[test]
fn a_layout_is_derived_and_never_saved() {
    let registration =
        crate::scene::registration_of("UiTextLayout").expect("UiTextLayout is registered by name");
    assert_eq!(
        registration.provenance,
        crate::ecs::ComponentProvenance::Derived
    );
    assert!(!registration.is_saved(), "never in a scene");
    assert!(!registration.is_resumed(), "never in a game save");
}

/// **A text spawned in a font already registered reshapes it alone.**
///
/// The font's copy is the one the shaper already holds. Registering it again,
/// and reshaping every text in the font, would make each text spawned in a
/// custom font (a chat line, a damage number) cost a parse of the font file
/// and a reshape of all its texts.
#[test]
fn a_text_spawned_in_a_font_already_registered_reshapes_it_alone() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    for content in ["First", "Second"] {
        scene.text(content, Some(BODY), 16.0);
    }
    scene.run();
    let registered = scene.shaper.registrations().len();
    let shaped = scene.shaper.requests().len();

    let third = scene.text("Third", Some(BODY), 16.0);
    scene.run();

    assert!(scene.layout(third).is_some(), "the new text is laid out");
    assert_eq!(
        scene.requests_since(shaped),
        vec![request("Third", BODY, 16.0)],
        "the new text alone is shaped"
    );
    assert_eq!(
        scene.registrations_since(registered),
        vec![],
        "the font's data did not change: nothing to register"
    );
}

/// **A font stored under the built-in face's id does not replace it.**
///
/// The built-in face is no asset: every text naming none shapes with the one
/// the shaper was built with, whatever the store holds under its id. A
/// refused registration under that id would drop the built-in face from the
/// shaper, and every built-in text with it.
#[test]
fn a_font_stored_under_the_built_in_id_does_not_replace_it() {
    let mut scene = Scene::new();
    let entity = scene.text("Built in", None, 16.0);
    scene.run();
    assert!(scene.layout(entity).is_some());

    scene.font(Font::BUILT_IN, UNREADABLE);
    scene.run();

    assert!(
        scene
            .shaper
            .registrations()
            .iter()
            .all(|(id, _)| *id != Font::BUILT_IN),
        "the built-in face is never registered: {:?}",
        scene.shaper.registrations()
    );
    assert!(
        scene.layout(entity).is_some(),
        "the built-in text keeps its layout"
    );
}

// --- a world gone back to a photo ---

/// **A text edited just before a sheet was laid is drawn as it reads after a wipe**: the
/// photo holds the edit, and the layout from before it.
#[test]
fn a_text_edited_right_before_a_sheet_was_laid_is_shaped_again_after_a_wipe() {
    let mut scene = Scene::new();
    let entity = scene.text("score 4", None, 16.0);
    scene.run();
    let edited = "score 5!".to_owned();
    scene
        .world
        .get_mut::<UiText>(entity)
        .expect("a text")
        .content = edited;
    scene.world.lay_sheet();
    scene.run();
    let shaped = fake_shape("score 5!", 16.0).glyphs;
    assert_eq!(scene.layout(entity).expect("laid out").glyphs, shaped);

    scene.world.wipe_sheet().expect("a sheet is laid");
    scene.run();

    let text = scene.world.get::<UiText>(entity).expect("a text");
    assert_eq!(text.content, "score 5!", "the photo holds the edit");
    assert_eq!(scene.layout(entity).expect("laid out").glyphs, shaped);
}

/// **A text is shaped with its font's file as it is after a wipe**: a font replaced since
/// the sheet was laid stays replaced, and the photo's layout holds the former one's glyphs.
#[test]
fn a_text_whose_font_was_replaced_since_is_shaped_again_after_a_wipe() {
    let mut scene = Scene::new();
    scene.font(BODY, b"body v1");
    scene.text("Hello", Some(BODY), 16.0);
    scene.run();
    scene.world.lay_sheet();
    scene.font(BODY, b"body v2");
    scene.run();
    assert_eq!(scene.shaper.requests().len(), 2, "shaped with each file");

    scene.world.wipe_sheet().expect("a sheet is laid");
    scene.run();

    let again = scene.requests_since(2);
    assert_eq!(again, vec![request("Hello", BODY, 16.0)]);
}
