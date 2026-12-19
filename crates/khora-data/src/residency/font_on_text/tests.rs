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

//! The font residency, run before `ui_text_layout` and `glyphs_on_gpu` as the
//! tick orders them, over a shaper and a rasteriser that record every file
//! they are handed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::font::Font;
use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::math::Vec2;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::Residency;
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::ui::text::{
    FontError, FontFamily, GlyphImage, GlyphKey, GlyphKind, GlyphRasterizer, ShapeError,
    ShapeRequest, ShapedGlyph, ShapedText, TextShaper,
};
use khora_core::Runtime;

use super::{FontOnText, FontsOnText};
use crate::assets::AssetEviction;
use crate::ecs::{AssetRef, DataSystemRegistration, Observer, SystemContext, World};
use crate::gpu::tests::device::RecordingDevice;
use crate::gpu::tests::free_unnamed_at_once;
use crate::tests::logs::{record_warnings, warnings};
use crate::ui::{GlyphAtlas, UiText, UiTextLayout, UiTransform};
use crate::AssetStore;

/// A font asset the tests name.
const BODY: AssetUUID = AssetUUID::from_bytes(*b"khora:test:body!");

/// The size every text is shaped at.
const SIZE: f32 = 16.0;

/// Bytes both recording backends refuse, as a real one refuses a file that is no font.
const UNREADABLE: &[u8] = b"not a font";

/// A file the [`ShaperRefusing`] shaper refuses and the recording rasteriser takes.
const SHAPER_ONLY_REFUSES: &[u8] = b"a face the shaper cannot read";

/// One registration call a recording backend received, with the very file it was handed.
#[derive(Debug, Clone)]
enum Call {
    /// `register_font(id, data)`.
    Register(AssetUUID, Arc<[u8]>),
    /// `unregister_font(id, data)`.
    Unregister(AssetUUID, Arc<[u8]>),
}

/// The fonts one recording backend holds, and every registration call it received.
///
/// It holds one file per uuid and knows `Font::BUILT_IN` from the start. It
/// refuses [`UNREADABLE`], keeping the file already there, and takes a file
/// off only when it is the one held, the same `Arc`.
#[derive(Default)]
struct Fonts {
    calls: Mutex<Vec<Call>>,
    held: Mutex<HashMap<AssetUUID, Arc<[u8]>>>,
}

impl Fonts {
    fn register(&self, id: AssetUUID, data: Arc<[u8]>) -> Result<(), FontError> {
        self.calls
            .lock_recovered()
            .push(Call::Register(id, Arc::clone(&data)));
        if &*data == UNREADABLE {
            return Err(FontError::Unreadable);
        }
        self.held.lock_recovered().insert(id, data);
        Ok(())
    }

    fn unregister(&self, id: AssetUUID, data: &Arc<[u8]>) {
        self.calls
            .lock_recovered()
            .push(Call::Unregister(id, Arc::clone(data)));
        let mut held = self.held.lock_recovered();
        if held.get(&id).is_some_and(|file| Arc::ptr_eq(file, data)) {
            held.remove(&id);
        }
    }

    /// Returns whether a text or glyph in `id` can be drawn.
    fn knows(&self, id: AssetUUID) -> bool {
        id == Font::BUILT_IN || self.held.lock_recovered().contains_key(&id)
    }

    /// Returns whether the file held under `id` is `data`, the same `Arc`.
    fn holds(&self, id: AssetUUID, data: &Arc<[u8]>) -> bool {
        self.held
            .lock_recovered()
            .get(&id)
            .is_some_and(|file| Arc::ptr_eq(file, data))
    }

    /// Returns the files registered under `id`, in call order.
    fn registered(&self, id: AssetUUID) -> Vec<Arc<[u8]>> {
        self.calls
            .lock_recovered()
            .iter()
            .filter_map(|call| match call {
                Call::Register(of, data) if *of == id => Some(Arc::clone(data)),
                _ => None,
            })
            .collect()
    }

    /// Returns the files unregistered under `id`, in call order.
    fn unregistered(&self, id: AssetUUID) -> Vec<Arc<[u8]>> {
        self.calls
            .lock_recovered()
            .iter()
            .filter_map(|call| match call {
                Call::Unregister(of, data) if *of == id => Some(Arc::clone(data)),
                _ => None,
            })
            .collect()
    }

    /// Returns how many calls, of either kind, named `id`.
    fn calls_about(&self, id: AssetUUID) -> usize {
        self.calls
            .lock_recovered()
            .iter()
            .filter(|call| match call {
                Call::Register(of, _) | Call::Unregister(of, _) => *of == id,
            })
            .count()
    }
}

/// A `TextShaper` over [`Fonts`] that records every text it shapes.
///
/// A text in a font it holds is one glyph per character, 8 px apart.
#[derive(Default)]
struct RecordingShaper {
    fonts: Fonts,
    shaped: Mutex<Vec<(String, AssetUUID)>>,
}

impl RecordingShaper {
    /// Returns every text shaped, with its font, in call order.
    fn shaped(&self) -> Vec<(String, AssetUUID)> {
        self.shaped.lock_recovered().clone()
    }
}

impl TextShaper for RecordingShaper {
    fn register_font(&self, id: AssetUUID, data: Arc<[u8]>) -> Result<FontFamily, FontError> {
        self.fonts.register(id, data).map(|()| FontFamily {
            name: "Recorded".to_owned(),
        })
    }

    fn unregister_font(&self, id: AssetUUID, data: &Arc<[u8]>) {
        self.fonts.unregister(id, data);
    }

    fn shape(&self, request: &ShapeRequest<'_>) -> Result<ShapedText, ShapeError> {
        self.shaped
            .lock_recovered()
            .push((request.text.to_owned(), request.font));
        if !self.fonts.knows(request.font) {
            return Err(ShapeError::UnknownFont(request.font));
        }
        let glyphs: Vec<ShapedGlyph> = request
            .text
            .chars()
            .enumerate()
            .map(|(i, c)| ShapedGlyph {
                id: c as u16,
                x: i as f32 * 8.0,
                y: request.size_px,
            })
            .collect();
        Ok(ShapedText {
            size: Vec2::new(glyphs.len() as f32 * 8.0, request.size_px),
            glyphs,
            lines: 1,
        })
    }
}

/// A `GlyphRasterizer` over [`Fonts`] that records every glyph it is asked for.
///
/// A glyph of a font it holds is a 4 × 4 mask.
#[derive(Default)]
struct RecordingRasterizer {
    fonts: Fonts,
    asked: Mutex<Vec<GlyphKey>>,
}

impl RecordingRasterizer {
    /// Returns how many glyphs of `font` it was asked to rasterise.
    fn times_asked_in(&self, font: AssetUUID) -> usize {
        self.asked
            .lock_recovered()
            .iter()
            .filter(|key| key.font == font)
            .count()
    }
}

impl GlyphRasterizer for RecordingRasterizer {
    fn register_font(&self, id: AssetUUID, data: Arc<[u8]>) -> Result<(), FontError> {
        self.fonts.register(id, data)
    }

    fn unregister_font(&self, id: AssetUUID, data: &Arc<[u8]>) {
        self.fonts.unregister(id, data);
    }

    fn rasterize(&self, key: &GlyphKey) -> Option<GlyphImage> {
        self.asked.lock_recovered().push(*key);
        self.fonts.knows(key.font).then(|| GlyphImage {
            width: 4,
            height: 4,
            left: 0,
            top: 4,
            kind: GlyphKind::Mask,
            pixels: vec![255; 16],
        })
    }
}

/// An application's own shaper over [`RecordingShaper`] that refuses
/// [`SHAPER_ONLY_REFUSES`], which the engine's rasteriser takes.
///
/// The SDK keeps an application's shaper beside its own rasteriser, so the
/// two backends need not agree on which files they read.
struct ShaperRefusing(Arc<RecordingShaper>);

impl TextShaper for ShaperRefusing {
    fn register_font(&self, id: AssetUUID, data: Arc<[u8]>) -> Result<FontFamily, FontError> {
        if &*data == SHAPER_ONLY_REFUSES {
            return Err(FontError::Unreadable);
        }
        self.0.register_font(id, data)
    }

    fn unregister_font(&self, id: AssetUUID, data: &Arc<[u8]>) {
        self.0.unregister_font(id, data);
    }

    fn shape(&self, request: &ShapeRequest<'_>) -> Result<ShapedText, ShapeError> {
        self.0.shape(request)
    }
}

/// The registered data system called `name`.
fn system(name: &'static str) -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is registered"))
}

/// A world, and a runtime holding the asset store and the recording text backends.
///
/// With the rasteriser come a recording graphics device and a glyph atlas, so
/// `glyphs_on_gpu` runs too.
struct Rig {
    world: World,
    runtime: Runtime,
    store: AssetStore,
    shaper: Arc<RecordingShaper>,
    rasterizer: Arc<RecordingRasterizer>,
}

impl Rig {
    /// A rig with both text backends, a device and a glyph atlas.
    fn new() -> Self {
        Self::build(true)
    }

    /// A rig whose runtime holds a shaper and no rasteriser.
    fn with_a_shaper_alone() -> Self {
        Self::build(false)
    }

    /// A rig whose shaper refuses [`SHAPER_ONLY_REFUSES`], which its rasteriser takes.
    fn with_a_shaper_refusing_what_the_rasteriser_takes() -> Self {
        let mut rig = Self::new();
        let shaper: Arc<dyn TextShaper> = Arc::new(ShaperRefusing(Arc::clone(&rig.shaper)));
        rig.runtime.backends.insert(shaper);
        rig
    }

    fn build(with_rasterizer: bool) -> Self {
        let store = AssetStore::new();
        let shaper = Arc::new(RecordingShaper::default());
        let rasterizer = Arc::new(RecordingRasterizer::default());
        let mut runtime = Runtime::new();
        runtime.resources.insert(store.clone());
        free_unnamed_at_once(&mut runtime);
        let backend: Arc<dyn TextShaper> = shaper.clone();
        runtime.backends.insert(backend);
        if with_rasterizer {
            let backend: Arc<dyn GlyphRasterizer> = rasterizer.clone();
            runtime.backends.insert(backend);
            let device: Arc<dyn GraphicsDevice> = Arc::new(RecordingDevice::default());
            runtime.backends.insert(device);
            runtime.resources.insert(Arc::new(GlyphAtlas::default()));
        }
        Self {
            world: World::new(),
            runtime,
            store,
            shaper,
            rasterizer,
        }
    }

    /// Runs the data system `name` once: handed the tick of its last run, its writes stamped with this one.
    fn run(&mut self, name: &'static str) {
        let observer = Observer::DataSystem(name);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let tick = self.world.begin_run();
        (system(name).run)(&mut self.world, &self.runtime, &mut OutputDeck::new(), ctx);
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
    }

    /// One frame of the font residency and the systems that read its copies, in the tick's order.
    fn frame(&mut self) {
        self.run(FontsOnText::NAME);
        self.run("ui_text_layout");
        self.run("glyphs_on_gpu");
    }

    /// The end-of-frame maintenance.
    fn maintenance(&self) {
        AssetEviction::new().tick(&self.world, &self.runtime);
    }

    /// Puts a font whose file is `data` in the store under `uuid`: it lands, or replaces the one there.
    fn land(&self, uuid: AssetUUID, data: &[u8]) {
        self.store.store::<Font>().write_recovered().insert(
            uuid,
            AssetHandle::new(Font {
                name: "Body".to_owned(),
                data: data.to_vec(),
            }),
        );
    }

    /// Spawns a text of `content` naming `font`, `None` for the built-in face.
    fn text(&mut self, content: &str, font: Option<AssetUUID>) -> EntityId {
        self.world.spawn((
            UiTransform::default(),
            UiText {
                content: content.to_owned(),
                font: font.map(AssetRef::Asset),
                size: SIZE,
                ..Default::default()
            },
        ))
    }

    /// Returns the file of the font copy the store holds for `uuid`.
    fn copy(&self, uuid: AssetUUID) -> Option<Arc<[u8]>> {
        self.store
            .store::<FontOnText>()
            .read_recovered()
            .get(&uuid)
            .map(|copy| Arc::clone(&copy.data))
    }

    fn layout(&self, entity: EntityId) -> Option<UiTextLayout> {
        self.world.get::<UiTextLayout>(entity).cloned()
    }
}

/// Returns whether every file of `files` is `expected`, the same `Arc`.
fn all_are(files: &[Arc<[u8]>], expected: &Arc<[u8]>) -> bool {
    files.iter().all(|file| Arc::ptr_eq(file, expected))
}

/// **A font is registered once on both backends, with one file.**
///
/// A font a text names lands: the run gives each backend one registration
/// under its uuid, both with the `Arc` its copy holds. A later run registers
/// nothing.
#[test]
fn a_font_is_registered_once_on_both_backends() {
    let mut rig = Rig::new();
    rig.land(BODY, b"body v1");
    let entity = rig.text("ab", Some(BODY));

    rig.frame();

    let copy = rig.copy(BODY).expect("the font has a copy");
    assert_eq!(&*copy, b"body v1", "the copy holds the font's file");
    let (shaper, rasterizer) = (
        rig.shaper.fonts.registered(BODY),
        rig.rasterizer.fonts.registered(BODY),
    );
    assert_eq!(
        (shaper.len(), rasterizer.len()),
        (1, 1),
        "one registration on each"
    );
    assert!(
        all_are(&shaper, &copy) && all_are(&rasterizer, &copy),
        "both backends are handed the copy's own `Arc`, not a copy of its bytes each"
    );
    assert_eq!(rig.layout(entity).expect("laid out").font, BODY);

    rig.frame();
    assert_eq!(
        (
            rig.shaper.fonts.registered(BODY).len(),
            rig.rasterizer.fonts.registered(BODY).len()
        ),
        (1, 1),
        "nothing registered again"
    );
}

/// **A refused font keeps the last good one on both backends.**
///
/// The font's file is replaced by bytes the backends refuse: its copy stays
/// the old one, its texts keep their layouts, nothing is unregistered, and
/// the refusal is logged once however many runs try it.
#[test]
fn a_refused_font_keeps_the_last_good_one_on_both_backends() {
    let mut rig = Rig::new();
    rig.land(BODY, b"body v1");
    let entity = rig.text("ab", Some(BODY));
    rig.frame();
    let good = rig.copy(BODY).expect("the premise: a copy");
    let layout = rig.layout(entity).expect("the premise: laid out");

    record_warnings();
    rig.land(BODY, UNREADABLE);
    for _ in 0..3 {
        rig.frame();
    }

    let held = rig.copy(BODY).expect("the copy stays");
    assert!(Arc::ptr_eq(&held, &good), "the copy is the last good one");
    assert_eq!(
        rig.layout(entity),
        Some(layout),
        "the text keeps its layout"
    );
    assert!(
        rig.shaper.fonts.unregistered(BODY).is_empty()
            && rig.rasterizer.fonts.unregistered(BODY).is_empty(),
        "nothing is taken off the backends"
    );
    assert!(
        rig.shaper.fonts.holds(BODY, &good) && rig.rasterizer.fonts.holds(BODY, &good),
        "both backends still hold the last good file"
    );
    let logged: Vec<String> = warnings()
        .into_iter()
        .filter(|line| line.contains(FontsOnText::NAME))
        .collect();
    assert_eq!(logged.len(), 1, "the refusal is logged once: {logged:?}");
}

/// **A font no text names is unregistered.**
///
/// The last text naming the font goes: after the maintenance both backends
/// were asked to take off the copy's file, and the copy is gone from the store.
#[test]
fn a_font_no_text_names_is_unregistered() {
    let mut rig = Rig::new();
    rig.land(BODY, b"body v1");
    let entity = rig.text("ab", Some(BODY));
    rig.frame();
    let copy = rig.copy(BODY).expect("the premise: a copy");

    assert!(rig.world.despawn(entity), "the text goes");
    rig.frame();
    rig.maintenance();

    let (shaper, rasterizer) = (
        rig.shaper.fonts.unregistered(BODY),
        rig.rasterizer.fonts.unregistered(BODY),
    );
    assert_eq!(
        (shaper.len(), rasterizer.len()),
        (1, 1),
        "one release on each backend"
    );
    assert!(
        all_are(&shaper, &copy) && all_are(&rasterizer, &copy),
        "each release passes the copy's file"
    );
    assert!(
        !rig.shaper.fonts.knows(BODY) && !rig.rasterizer.fonts.knows(BODY),
        "neither backend holds the font any more"
    );
    assert_eq!(rig.copy(BODY), None, "the copy is gone from the store");
}

/// **A reloaded font reshapes its texts and forgets its glyphs, once.**
///
/// A new file for the font: it is registered once more on each backend, each
/// text in it is shaped once, and its glyphs are rasterised again once. The
/// old copy's release at the maintenance passes the old file, so the new one
/// stays on both backends.
#[test]
fn a_reloaded_font_reshapes_and_forgets_its_glyphs_once() {
    let mut rig = Rig::new();
    rig.land(BODY, b"body v1");
    let first = rig.text("ab", Some(BODY));
    let second = rig.text("cd", Some(BODY));
    let built_in = rig.text("ab", None);
    rig.frame();
    let old = rig.copy(BODY).expect("the premise: a copy");
    let shaped = rig.shaper.shaped().len();
    assert_eq!(
        rig.rasterizer.times_asked_in(BODY),
        4,
        "the premise: each glyph of the font rasterised once"
    );
    let built_in_glyphs = rig.rasterizer.times_asked_in(Font::BUILT_IN);

    rig.land(BODY, b"body v2");
    rig.frame();

    let new = rig.copy(BODY).expect("the new file has a copy");
    assert_eq!(&*new, b"body v2");
    for (backend, registered) in [
        ("shaper", rig.shaper.fonts.registered(BODY)),
        ("rasteriser", rig.rasterizer.fonts.registered(BODY)),
    ] {
        assert_eq!(
            registered.len(),
            2,
            "the {backend} gets the new file once more"
        );
        assert!(
            Arc::ptr_eq(&registered[1], &new),
            "the {backend} is handed the new copy's file"
        );
    }
    let mut reshaped = rig.shaper.shaped()[shaped..].to_vec();
    reshaped.sort();
    assert_eq!(
        reshaped,
        vec![("ab".to_owned(), BODY), ("cd".to_owned(), BODY)],
        "each text in the font shaped once, the built-in one not at all"
    );
    assert_eq!(
        rig.rasterizer.times_asked_in(BODY),
        8,
        "the font's glyphs are forgotten and rasterised again, once each"
    );
    assert_eq!(
        rig.rasterizer.times_asked_in(Font::BUILT_IN),
        built_in_glyphs,
        "the built-in font's glyphs are kept"
    );

    rig.frame();
    assert_eq!(rig.shaper.fonts.registered(BODY).len(), 2, "not again");
    assert_eq!(rig.shaper.shaped().len(), shaped + 2, "nothing reshaped");
    assert_eq!(rig.rasterizer.times_asked_in(BODY), 8, "nothing forgotten");

    rig.maintenance();
    for (backend, fonts) in [
        ("shaper", &rig.shaper.fonts),
        ("rasteriser", &rig.rasterizer.fonts),
    ] {
        let released = fonts.unregistered(BODY);
        assert!(
            released.len() == 1 && Arc::ptr_eq(&released[0], &old),
            "the {backend} is asked to take off the old file alone: {} releases",
            released.len()
        );
        assert!(fonts.holds(BODY, &new), "the {backend} keeps the new file");
    }
    for entity in [first, second, built_in] {
        assert!(rig.layout(entity).is_some(), "{entity:?} keeps its layout");
    }
}

/// **The built-in font is never a copy.**
///
/// A font stored under `Font::BUILT_IN` is refused: the uuid is the backends'
/// own, and nothing is registered or unregistered under it.
#[test]
fn the_built_in_font_is_never_a_copy() {
    let mut rig = Rig::new();
    let unnamed = rig.text("ab", None);
    let named = rig.text("cd", Some(Font::BUILT_IN));
    rig.land(Font::BUILT_IN, b"impostor");

    rig.frame();
    rig.frame();
    rig.maintenance();

    assert_eq!(
        rig.copy(Font::BUILT_IN),
        None,
        "no copy of the built-in uuid"
    );
    assert_eq!(
        (
            rig.shaper.fonts.calls_about(Font::BUILT_IN),
            rig.rasterizer.fonts.calls_about(Font::BUILT_IN)
        ),
        (0, 0),
        "nothing registered or unregistered under the built-in uuid"
    );
    for entity in [unnamed, named] {
        assert_eq!(
            rig.layout(entity).expect("laid out").font,
            Font::BUILT_IN,
            "{entity:?} is shaped in the backends' own built-in face"
        );
    }
}

/// **A runtime with a shaper alone registers its fonts**, and its texts are shaped.
#[test]
fn a_runtime_with_a_shaper_alone_registers_its_fonts() {
    let mut rig = Rig::with_a_shaper_alone();
    rig.land(BODY, b"body v1");
    let entity = rig.text("ab", Some(BODY));

    rig.frame();

    let copy = rig.copy(BODY).expect("the font has a copy");
    let registered = rig.shaper.fonts.registered(BODY);
    assert!(
        registered.len() == 1 && all_are(&registered, &copy),
        "the shaper is handed the copy's file once: {} registrations",
        registered.len()
    );
    assert_eq!(rig.layout(entity).expect("laid out").font, BODY);
}

/// **A text whose font has no copy is not shaped**, and is laid out in the run its copy lands.
#[test]
fn a_text_whose_font_has_no_copy_is_not_shaped() {
    let mut rig = Rig::new();
    let entity = rig.text("ab", Some(BODY));
    rig.frame();
    rig.frame();
    assert_eq!(rig.layout(entity), None, "no layout before the font lands");
    assert!(
        rig.shaper.shaped().iter().all(|(_, font)| *font != BODY),
        "nothing is shaped in a font with no copy: {:?}",
        rig.shaper.shaped()
    );

    rig.land(BODY, b"body v1");
    rig.frame();

    assert_eq!(
        rig.layout(entity)
            .expect("laid out in the run the copy lands")
            .font,
        BODY
    );
}

/// **A file the shaper refuses leaves both backends on the last good one.**
///
/// The rasteriser takes the new file and the shaper refuses it: the copy
/// stays the old file, so the rasteriser must hold it too, or the glyph ids
/// shaped in the old file are drawn from the new one.
#[test]
fn a_file_the_shaper_refuses_leaves_both_backends_on_the_last_good_one() {
    let mut rig = Rig::with_a_shaper_refusing_what_the_rasteriser_takes();
    rig.land(BODY, b"body v1");
    let entity = rig.text("ab", Some(BODY));
    rig.frame();
    let good = rig.copy(BODY).expect("the premise: a copy");

    rig.land(BODY, SHAPER_ONLY_REFUSES);
    rig.frame();

    let held = rig.copy(BODY).expect("the copy stays");
    assert!(Arc::ptr_eq(&held, &good), "the copy is the last good one");
    assert!(rig.layout(entity).is_some(), "the text keeps its layout");
    assert!(
        rig.shaper.fonts.holds(BODY, &good),
        "the shaper holds the last good file"
    );
    assert!(
        rig.rasterizer.fonts.holds(BODY, &good),
        "the rasteriser holds the copy's file, the one the text was shaped in"
    );
}

/// **A font the shaper refuses is left on neither backend.**
///
/// The font never gets a copy, so no release will ever take it off: the
/// rasteriser must not keep the file it was handed before the shaper refused.
#[test]
fn a_font_the_shaper_refuses_is_left_on_neither_backend() {
    let mut rig = Rig::with_a_shaper_refusing_what_the_rasteriser_takes();
    rig.land(BODY, SHAPER_ONLY_REFUSES);
    let entity = rig.text("ab", Some(BODY));

    rig.frame();
    assert!(rig.world.despawn(entity), "the text goes");
    rig.frame();
    rig.maintenance();

    assert_eq!(rig.copy(BODY), None, "the premise: no copy");
    assert!(
        !rig.rasterizer.fonts.knows(BODY),
        "the rasteriser keeps a file no copy holds, so nothing ever takes it off"
    );
}
