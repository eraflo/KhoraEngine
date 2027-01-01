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

//! The scenes and frames the UI lane's tests share, on a fake GPU.
//!
//! Each UI image atlas is made on a GPU of its own, counting from
//! [`ATLAS_IDS`], so the lane's GPU holds the lane's objects alone and two
//! atlases never share a view.
//!
//! The glyph atlas is filled as the engine fills it: by the engine's own
//! `glyphs_on_gpu` `DataSystem`, over a world of laid-out texts, rasterising
//! through a fake rasteriser whose images have known sizes and offsets, on a
//! GPU of its own counting from [`GLYPH_IDS`]. A test tells the quads' draws
//! from the glyphs' by the shader of their pipeline, wherever the lane
//! records them.
//!
//! A frame is what the engine hands the UI lane: the `UiScene` on the bus,
//! stamped for the frame, the frame's `Target`, a runtime holding the image
//! atlas and the glyph atlas among its resources, and an `OutputSink` whose
//! pass opens on the lane's GPU.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::gpu::GpuSetup;
use khora_core::lane::erased::{AnyLane, Erased, LaneRun, RunOutcome};
use khora_core::lane::guard::InputRefusal;
use khora_core::lane::io::{FrameId, InputSource, OutputSink, Target, TargetKey};
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::math::{Extent2D, Vec2, Vec4};
use khora_core::renderer::api::command::{
    BindGroupId, BindingType, BufferBindingType, CommandBufferId,
};
use khora_core::renderer::api::pipeline::{LayoutSpec, PipelineSpec};
use khora_core::renderer::api::resource::{BufferId, TextureFormat, TextureViewId};
use khora_core::renderer::api::util::AtlasRect;
use khora_core::renderer::GraphicsDevice;
use khora_core::ui::text::{
    FontError, GlyphImage, GlyphKey, GlyphKind, GlyphRasterizer, ShapedGlyph,
};
use khora_core::ui::types::UiRect;
use khora_core::Runtime;
use khora_data::ecs::{AssetRef, DataSystemRegistration, SystemContext, Tick, World};
use khora_data::render::{PassDescriptor, ResourceId, UiPassSlot};
use khora_data::residency::UiImageRect;
use khora_data::ui::{
    ExtractedUiNode, ExtractedUiText, GlyphAtlas, GlyphSlot, UiBorder, UiColor, UiImage,
    UiImageAtlas, UiScene, UiTextLayout, UiTransform,
};
use khora_data::AssetStore;
use khora_lanes::ui::UiLane;
use khora_testkit::{BoundResource, Draw, FakeGpu, FakePipelines, RecordedPass};

use crate::gpu_checks::floats;

/// The UI lane's one level.
pub const LEVEL: usize = 0;

/// The shader the UI pipeline is composed from.
pub const UI_SHADER: &str = "khora::pipelines::ui";

/// The shader the UI's glyph pipeline is composed from.
pub const UI_TEXT_SHADER: &str = "khora::pipelines::ui_text";

/// The frame's colour attachment, made by the renderer, not the lane.
pub const COLOR_VIEW: TextureViewId = TextureViewId(9_000_001);
/// The frame's depth attachment, made by the renderer, not the lane.
pub const DEPTH_VIEW: TextureViewId = TextureViewId(9_000_002);

/// First id of the image atlases' own GPUs: never an id the lane's GPU or the
/// pipeline system hands out.
pub const ATLAS_IDS: usize = 7_000_000;

/// First id of the glyph atlases' own GPUs, above the image atlases'.
pub const GLYPH_IDS: usize = 8_000_000;

/// The bytes one UI node takes in the instance storage: the shader's
/// `UiInstance` — position, size, colour, params, uv min, uv max — sixteen
/// floats.
pub const INSTANCE_BYTES: u64 = 64;

/// The nodes the instance storage held when it stopped silently past them.
pub const OLD_CAPACITY: usize = 1024;

/// The floats one glyph takes in the glyph instance storage, as
/// `ui_text.wgsl` reads it — in the order of the quads' `UiInstance`:
/// position (2), size (2), colour (4), params (4: `1.0` when it samples the
/// colour atlas, `0.0` the mask atlas, then three unused), uv min (2), uv max
/// (2).
pub const GLYPH_FLOATS: usize = 16;

/// What `ui_text.wgsl` binds, `(group, binding, slot)`: the projection at
/// 0.0; the glyph instances at 1.0; the mask atlas at 2.0, the colour atlas
/// at 2.1 and their sampler at 2.2. The shader's own test in khora-infra
/// pins the same set.
pub const UI_TEXT_BINDINGS: [(u32, u32, Slot); 5] = [
    (0, 0, Slot::Uniform),
    (1, 0, Slot::Storage),
    (2, 0, Slot::Texture),
    (2, 1, Slot::Texture),
    (2, 2, Slot::Sampler),
];

/// What one binding of a layout holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    Uniform,
    Storage,
    Texture,
    Sampler,
}

/// What `spec`'s inline layouts bind, `(group, binding, slot)`.
pub fn bindings_of(spec: &PipelineSpec) -> BTreeSet<(u32, u32, Slot)> {
    spec.bind_group_layouts
        .iter()
        .enumerate()
        .flat_map(|(group, layout)| match layout {
            LayoutSpec::Inline { entries, .. } => entries
                .iter()
                .map(|entry| {
                    let slot = match entry.ty {
                        BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            ..
                        } => Slot::Uniform,
                        BindingType::Buffer { .. } => Slot::Storage,
                        BindingType::Texture { .. } => Slot::Texture,
                        BindingType::Sampler(_) => Slot::Sampler,
                    };
                    (group as u32, entry.binding, slot)
                })
                .collect::<Vec<_>>(),
            LayoutSpec::Named(_) => Vec::new(),
        })
        .collect()
}

// ─── The glyphs ─────────────────────────────────────────────────────────────

/// The font every text of the tests is laid out in.
pub const BODY: AssetUUID = AssetUUID::from_bytes(*b"khora:test:lane!");

/// The size every text of the tests is laid out at, in pixels per em.
pub const SIZE_PX: f32 = 16.0;

/// The glyph the fake rasteriser draws nothing for: a space.
pub const SPACE: u16 = b' ' as u16;

/// Glyph ids from this one up are colour glyphs to the fake rasteriser;
/// every other glyph but [`SPACE`] is a mask.
pub const COLOR_GLYPHS: u16 = 1000;

/// What the fake rasteriser makes of a mask glyph: a 5 × 8 coverage mask,
/// one pixel right of its pen, its top 7 pixels above the baseline.
pub const MASK_WIDTH: u32 = 5;
pub const MASK_HEIGHT: u32 = 8;
pub const MASK_LEFT: i32 = 1;
pub const MASK_TOP: i32 = 7;

/// What it makes of a colour glyph: a 6 × 6 RGBA image, one pixel left of
/// its pen, its top 9 pixels above the baseline.
pub const COLOR_WIDTH: u32 = 6;
pub const COLOR_HEIGHT: u32 = 6;
pub const COLOR_LEFT: i32 = -1;
pub const COLOR_TOP: i32 = 9;

/// A rasteriser of fixed images: a [`SPACE`] draws nothing, a glyph from
/// [`COLOR_GLYPHS`] up is a colour image, any other a mask.
struct FakeRasterizer;

impl GlyphRasterizer for FakeRasterizer {
    fn register_font(&self, _id: AssetUUID, _data: Arc<[u8]>) -> Result<(), FontError> {
        Ok(())
    }

    fn unregister_font(&self, _id: AssetUUID, _data: &Arc<[u8]>) {}

    fn rasterize(&self, key: &GlyphKey) -> Option<GlyphImage> {
        if key.glyph == SPACE {
            None
        } else if key.glyph >= COLOR_GLYPHS {
            Some(GlyphImage {
                width: COLOR_WIDTH,
                height: COLOR_HEIGHT,
                left: COLOR_LEFT,
                top: COLOR_TOP,
                kind: GlyphKind::Color,
                pixels: vec![200; (COLOR_WIDTH * COLOR_HEIGHT * 4) as usize],
            })
        } else {
            Some(GlyphImage {
                width: MASK_WIDTH,
                height: MASK_HEIGHT,
                left: MASK_LEFT,
                top: MASK_TOP,
                kind: GlyphKind::Mask,
                pixels: vec![255; (MASK_WIDTH * MASK_HEIGHT) as usize],
            })
        }
    }
}

/// The key the glyph atlas holds `glyph` of a [`BODY`] text at [`SIZE_PX`]
/// under: the key `glyphs_on_gpu` makes it resident under.
pub fn key(glyph: &ShapedGlyph) -> GlyphKey {
    GlyphKey::new(BODY, glyph.id, SIZE_PX, glyph.x)
}

/// A glyph atlas, filled as the engine fills it: `glyphs_on_gpu` run over a
/// world of laid-out texts, with the fake rasteriser, on a GPU of its own.
pub struct Glyphs {
    world: World,
    runtime: Runtime,
    /// The atlas, as the engine's `GlyphAtlas` resource.
    pub atlas: Arc<GlyphAtlas>,
    last_seen: Tick,
}

impl Glyphs {
    /// An empty atlas, its textures not made yet.
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let first = GLYPH_IDS + 100 * NEXT.fetch_add(1, Ordering::Relaxed);
        let atlas = Arc::new(GlyphAtlas::default());
        let mut runtime = Runtime::new();
        runtime
            .backends
            .insert(Arc::new(FakeGpu::counting_from(first)) as Arc<dyn GraphicsDevice>);
        runtime
            .backends
            .insert(Arc::new(FakeRasterizer) as Arc<dyn GlyphRasterizer>);
        runtime.resources.insert(Arc::clone(&atlas));
        Self {
            world: World::new(),
            runtime,
            atlas,
            last_seen: Tick(0),
        }
    }

    /// Lays `glyphs` — `(id, x, y)` each — out as one [`BODY`] text at
    /// [`SIZE_PX`], and makes them resident as the engine does, through one
    /// run of `glyphs_on_gpu`. Returns the glyphs, as a `UiTextLayout` holds
    /// them.
    pub fn resident(&mut self, glyphs: &[(u16, f32, f32)]) -> Vec<ShapedGlyph> {
        let shaped: Vec<ShapedGlyph> = glyphs
            .iter()
            .map(|&(id, x, y)| ShapedGlyph { id, x, y })
            .collect();
        self.world.spawn((
            UiTransform::default(),
            UiTextLayout {
                font: BODY,
                size_px: SIZE_PX,
                size: Vec2::new(64.0, SIZE_PX),
                lines: 1,
                glyphs: shaped.clone(),
            },
        ));
        let system = khora_script::inventory::iter::<DataSystemRegistration>
            .into_iter()
            .find(|system| system.name == "glyphs_on_gpu")
            .expect("the engine registers `glyphs_on_gpu`");
        let tick = self.world.begin_run();
        (system.run)(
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
        shaped
    }

    /// The slot `glyph` has in the atlas; panics when it has none.
    pub fn slot(&self, glyph: &ShapedGlyph) -> GlyphSlot {
        self.atlas
            .slot(&key(glyph))
            .unwrap_or_else(|| panic!("{glyph:?} is resident"))
    }

    /// The views of the two atlases, `(mask, colour)`.
    pub fn views(&self) -> (Option<TextureViewId>, Option<TextureViewId>) {
        self.atlas.views()
    }
}

/// One glyph instance, as the lane uploaded it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphQuad {
    /// Its top-left corner, in UI pixels.
    pub pos: Vec2,
    /// Its size, in pixels.
    pub size: Vec2,
    pub color: Vec4,
    /// Whether it samples the colour atlas rather than the mask atlas.
    pub color_glyph: bool,
    /// Its rect in its atlas, in UV.
    pub uv_min: Vec2,
    pub uv_max: Vec2,
}

impl GlyphQuad {
    /// The instance `floats` — [`GLYPH_FLOATS`] of them — hold.
    pub fn read(floats: &[f32]) -> Self {
        assert_eq!(floats.len(), GLYPH_FLOATS, "{floats:?}");
        let color_glyph = if floats[8] == 0.0 {
            false
        } else if floats[8] == 1.0 {
            true
        } else {
            panic!(
                "a glyph samples the mask (0) or the colour (1) atlas, not {}",
                floats[8]
            )
        };
        Self {
            pos: Vec2::new(floats[0], floats[1]),
            size: Vec2::new(floats[2], floats[3]),
            color: Vec4::new(floats[4], floats[5], floats[6], floats[7]),
            color_glyph,
            uv_min: Vec2::new(floats[12], floats[13]),
            uv_max: Vec2::new(floats[14], floats[15]),
        }
    }
}

// ─── Scenes ─────────────────────────────────────────────────────────────────

/// A target of `width`×`height` pixels, its colour in `color` and its depth,
/// when `depth` names a format, in that format; one sample per pixel.
pub fn target(
    width: u32,
    height: u32,
    color: TextureFormat,
    depth: Option<TextureFormat>,
) -> Target {
    sampled_target(width, height, color, depth, 1)
}

/// [`target`] with `samples` samples per pixel.
pub fn sampled_target(
    width: u32,
    height: u32,
    color: TextureFormat,
    depth: Option<TextureFormat>,
    samples: u32,
) -> Target {
    Target {
        color: COLOR_VIEW,
        depth: depth.map(|_| DEPTH_VIEW),
        size: Extent2D { width, height },
        key: TargetKey {
            color,
            depth,
            samples,
        },
    }
}

/// The target most frames draw into: 800×600, sRGB colour, 32-bit float
/// depth (the frame has one; the UI never tests it).
pub fn default_target() -> Target {
    target(
        800,
        600,
        TextureFormat::Rgba8UnormSrgb,
        Some(TextureFormat::Depth32Float),
    )
}

/// The same target at another size.
pub fn sized(width: u32, height: u32) -> Target {
    Target {
        size: Extent2D { width, height },
        ..default_target()
    }
}

/// A plain node at `pos`, `size` big: no colour, no border, no image.
pub fn node(pos: Vec2, size: Vec2) -> ExtractedUiNode {
    ExtractedUiNode {
        pos,
        size,
        color: None,
        border: None,
        image: None,
        z_index: 0,
    }
}

/// The `k`-th node of a column: at `(0, 30k)`, 100×20.
pub fn nth_node(k: usize) -> ExtractedUiNode {
    node(Vec2::new(0.0, 30.0 * k as f32), Vec2::new(100.0, 20.0))
}

/// A node in `color`, with a border `width` wide on its left and corners
/// `radius` round.
pub fn styled_node(pos: Vec2, size: Vec2, color: Vec4, width: f32, radius: f32) -> ExtractedUiNode {
    ExtractedUiNode {
        color: Some(UiColor(color)),
        border: Some(UiBorder {
            width: UiRect {
                left: width,
                right: width,
                top: width,
                bottom: width,
            },
            color: UiColor(Vec4::ONE),
            radius,
        }),
        ..node(pos, size)
    }
}

/// A node showing the image `texture`.
pub fn image_node(pos: Vec2, size: Vec2, texture: AssetUUID) -> ExtractedUiNode {
    ExtractedUiNode {
        image: Some(UiImage {
            texture: Some(AssetRef::Asset(texture)),
        }),
        ..node(pos, size)
    }
}

/// A [`BODY`] text at [`SIZE_PX`] at `pos` on layer `z_index`, in `color`,
/// of `glyphs`.
pub fn glyph_text(pos: Vec2, color: Vec4, z_index: i32, glyphs: &[ShapedGlyph]) -> ExtractedUiText {
    ExtractedUiText {
        pos,
        color,
        z_index,
        font: BODY,
        size_px: SIZE_PX,
        glyphs: Arc::from(glyphs),
    }
}

/// The `k`-th text of a column: at `(4, 30k + 2)`, white, of one glyph no
/// atlas holds.
pub fn nth_text(k: usize) -> ExtractedUiText {
    glyph_text(
        Vec2::new(4.0, 30.0 * k as f32 + 2.0),
        Vec4::ONE,
        0,
        &[ShapedGlyph {
            id: 65 + k as u16,
            x: 0.0,
            y: 12.0,
        }],
    )
}

/// The glyphs the text of [`Scene::with_resident_text`] holds: "Hi", two
/// masks.
pub const RESIDENT_GLYPHS: usize = 2;

/// A UI image atlas whose GPU texture exists, as the `image_on_gpu`
/// residency leaves it once a UI image is wanted. Its texture and view come
/// from a GPU of its own, so no two atlases share a view.
pub fn gpu_atlas() -> Arc<UiImageAtlas> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let first = ATLAS_IDS + 100 * NEXT.fetch_add(1, Ordering::Relaxed);
    let atlas = UiImageAtlas::new();
    assert!(
        atlas.ensure_atlas(&FakeGpu::counting_from(first)),
        "the atlas is made on its own GPU"
    );
    Arc::new(atlas)
}

/// The view of `atlas`'s GPU texture; panics when it has none.
pub fn atlas_view(atlas: &UiImageAtlas) -> TextureViewId {
    atlas
        .lock_atlas()
        .and_then(|guard| guard.as_ref().map(|atlas| atlas.view()))
        .expect("the atlas has a GPU texture")
}

/// A rect of the atlas, from `(u0, v0)` to `(u1, v1)`.
pub fn rect(u0: f32, v0: f32, u1: f32, v1: f32) -> AtlasRect {
    AtlasRect {
        min: Vec2::new(u0, v0),
        max: Vec2::new(u1, v1),
    }
}

/// What a frame hands the UI lane: the scene on the bus, the target, the
/// image atlas, the glyph atlas and the asset store holding each image's rect.
pub struct Scene {
    pub ui: UiScene,
    pub target: Option<Target>,
    pub atlas: Arc<UiImageAtlas>,
    pub glyphs: Arc<GlyphAtlas>,
    pub store: AssetStore,
}

thread_local! {
    /// The atlas every scene of one test shares, as the engine's one
    /// `UiImageAtlas` resource is shared by every frame.
    static THE_ATLAS: Arc<UiImageAtlas> = gpu_atlas();
    /// The glyph atlas every scene of one test shares unless it says
    /// otherwise: empty, so no glyph of [`nth_text`] has a slot.
    static THE_GLYPHS: Arc<GlyphAtlas> = Arc::new(GlyphAtlas::default());
}

impl Scene {
    /// A scene of one node and one text, drawn into [`default_target`], with
    /// the test's one atlas, holding its GPU texture, and the test's empty
    /// glyph atlas: the text has no glyph to draw.
    pub fn new() -> Self {
        Self {
            ui: UiScene {
                nodes: vec![nth_node(0)],
                texts: vec![nth_text(0)],
            },
            target: Some(default_target()),
            atlas: THE_ATLAS.with(Arc::clone),
            glyphs: THE_GLYPHS.with(Arc::clone),
            store: AssetStore::new(),
        }
    }

    /// Stores `rect` as the rect `image` is placed at, on the atlas's first
    /// page, as the `image_on_gpu` residency stores it.
    pub fn place(&self, image: AssetUUID, rect: AtlasRect) {
        self.store
            .store::<UiImageRect>()
            .write()
            .expect("the rect store")
            .insert(image, AssetHandle::new(UiImageRect { rect, page: 0 }));
    }

    /// The same scene with no node and no text.
    pub fn empty(mut self) -> Self {
        self.ui = UiScene::default();
        self
    }

    /// The same scene with these nodes, and no other.
    pub fn with_nodes(mut self, nodes: Vec<ExtractedUiNode>) -> Self {
        self.ui.nodes = nodes;
        self
    }

    /// The same scene with `count` nodes.
    pub fn with_node_count(self, count: usize) -> Self {
        self.with_nodes((0..count).map(nth_node).collect())
    }

    /// The same scene with these texts, and no other.
    pub fn with_texts(mut self, texts: Vec<ExtractedUiText>) -> Self {
        self.ui.texts = texts;
        self
    }

    /// The same scene with `count` texts.
    pub fn with_text_count(self, count: usize) -> Self {
        self.with_texts((0..count).map(nth_text).collect())
    }

    /// The same scene drawn into `target`.
    pub fn into_target(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    /// The same scene with no target handed to the lane.
    pub fn without_a_target(mut self) -> Self {
        self.target = None;
        self
    }

    /// The same scene with `atlas` as the UI image atlas.
    pub fn with_atlas(mut self, atlas: Arc<UiImageAtlas>) -> Self {
        self.atlas = atlas;
        self
    }

    /// The same scene with `glyphs` as the glyph atlas.
    pub fn with_glyphs(mut self, glyphs: Arc<GlyphAtlas>) -> Self {
        self.glyphs = glyphs;
        self
    }

    /// The same scene whose one text, "Hi" at `(4, 2)` in white, has its
    /// [`RESIDENT_GLYPHS`] mask glyphs resident in a glyph atlas of its own,
    /// which has no colour atlas.
    pub fn with_resident_text(self) -> Self {
        let mut glyphs = Glyphs::new();
        let shaped = glyphs.resident(&[(u16::from(b'H'), 0.0, 12.0), (u16::from(b'i'), 9.0, 12.0)]);
        self.with_glyphs(Arc::clone(&glyphs.atlas))
            .with_texts(vec![glyph_text(Vec2::new(4.0, 2.0), Vec4::ONE, 0, &shaped)])
    }
}

// ─── A frame ────────────────────────────────────────────────────────────────

/// The pass one record closed, as its slot held it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedPass {
    pub name: &'static str,
    pub reads: Vec<ResourceId>,
    pub writes: Vec<ResourceId>,
    pub command_buffer: CommandBufferId,
}

/// What one record gave back.
pub struct Recorded {
    /// The run as the agent sees it.
    pub run: LaneRun,
    /// The committed pass; `None` when the slot holds none.
    pub pass: Option<ClosedPass>,
}

impl Recorded {
    /// Panics unless the lane recorded and its pass was committed.
    pub fn recorded(&self) -> &ClosedPass {
        match &self.run.outcome {
            RunOutcome::Recorded(_) => {}
            other => panic!("the UI lane did not record: {other:?}"),
        }
        self.pass
            .as_ref()
            .expect("a recorded run closes the UI pass into its slot")
    }

    /// Panics unless the frame failed and committed nothing.
    pub fn failed(&self) {
        assert!(
            matches!(self.run.outcome, RunOutcome::Failed(_)),
            "the frame fails: {:?}",
            self.run.outcome
        );
        assert!(self.pass.is_none(), "a failed frame commits no pass");
    }

    /// The refusal of the frame's inputs; panics unless they were refused.
    pub fn refused(&self) -> InputRefusal {
        match &self.run.outcome {
            RunOutcome::Refused(refusal) => *refusal,
            other => panic!("expected the inputs to be refused, got {other:?}"),
        }
    }
}

/// The UI lane, kept across frames, on a fake GPU.
pub struct Ui {
    lane: Erased<UiLane>,
    pub device: FakeGpu,
    pub pipelines: FakePipelines,
    frame: u64,
}

impl Ui {
    pub fn new() -> Self {
        Self {
            lane: Erased::new(UiLane::default()),
            device: FakeGpu::new(),
            pipelines: FakePipelines::default(),
            frame: 0,
        }
    }

    /// The lane, erased as its agent holds it.
    pub fn lane(&self) -> &dyn AnyLane {
        &self.lane
    }

    /// Records the next frame over `scene`.
    pub fn record(&mut self, scene: &Scene) -> Recorded {
        self.frame += 1;
        let frame = FrameId(self.frame);
        let mut bus = LaneBus::new();
        bus.set_frame(frame);
        bus.publish(scene.ui.clone());
        let mut runtime = Runtime::new();
        runtime.resources.insert(Arc::clone(&scene.atlas));
        runtime.resources.insert(Arc::clone(&scene.glyphs));
        runtime.resources.insert(scene.store.clone());
        let mut deck = OutputDeck::new();
        let run = {
            let mut inputs = InputSource::new(frame, &bus, &runtime);
            if let Some(target) = scene.target {
                inputs = inputs.with_target(target);
            }
            let mut outputs = OutputSink::new(&mut deck).with_device(&self.device);
            let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
            self.lane.run(LEVEL, &mut inputs, &mut outputs, &mut gpu)
        };
        Recorded {
            run,
            pass: deck
                .contains::<UiPassSlot>()
                .then(|| deck.take::<UiPassSlot>().0)
                .flatten()
                .map(|contribution| {
                    let PassDescriptor {
                        name,
                        reads,
                        writes,
                    } = contribution.descriptor;
                    ClosedPass {
                        name,
                        reads,
                        writes,
                        command_buffer: contribution.command_buffer,
                    }
                }),
        }
    }

    /// Shuts the lane down on its device.
    pub fn shut_down(&mut self) {
        let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
        self.lane.shutdown(&mut gpu);
    }

    /// The level's graphics memory, as the lane quotes it now.
    pub fn quoted_memory(&self) -> u64 {
        self.lane().levels()[LEVEL].memory.gpu
    }

    /// The `n`-th render pass the lane recorded that draws something.
    pub fn quad_pass(&self, n: usize) -> RecordedPass {
        let mut drawn = self.device.passes();
        drawn.retain(|pass| !pass.draws.is_empty());
        drawn
            .get(n)
            .cloned()
            .unwrap_or_else(|| panic!("no quad pass #{n}: {drawn:?}"))
    }

    /// The draws of `passes` made with a pipeline of `shader`, in the order made.
    fn draws_with(&self, shader: &str, passes: Vec<RecordedPass>) -> Vec<Draw> {
        let built = self.pipelines.of(shader);
        passes
            .into_iter()
            .flat_map(|pass| pass.draws)
            .filter(|draw| built.iter().any(|(id, _)| draw.pipeline == Some(*id)))
            .collect()
    }

    /// Every draw of the UI's quads, in the order made.
    pub fn quad_draws(&self) -> Vec<Draw> {
        self.draws_with(UI_SHADER, self.device.passes())
    }

    /// Every draw of glyphs, in the order made.
    pub fn glyph_draws(&self) -> Vec<Draw> {
        self.draws_with(UI_TEXT_SHADER, self.device.passes())
    }

    /// The glyph draws recorded through the encoder of `buffer`, in order.
    pub fn glyph_draws_in(&self, buffer: CommandBufferId) -> Vec<Draw> {
        self.draws_with(UI_TEXT_SHADER, self.device.passes_into(buffer))
    }

    /// The glyph instances drawn through the encoder of `buffer`, in draw
    /// order, as the storage bound at group 1 holds them now — read right
    /// after the frame.
    pub fn glyphs_drawn_in(&self, buffer: CommandBufferId) -> Vec<GlyphQuad> {
        self.glyph_draws_in(buffer)
            .iter()
            .flat_map(|draw| {
                let storage = self.device.buffer_of(draw.group(1));
                let all = floats(&self.device.contents(storage));
                let instances: Vec<GlyphQuad> = all
                    .chunks_exact(GLYPH_FLOATS)
                    .skip(draw.instances.start as usize)
                    .take(draw.instances.len())
                    .map(GlyphQuad::read)
                    .collect();
                assert_eq!(
                    instances.len(),
                    draw.instances.len(),
                    "draw #{} reads past its storage",
                    draw.seq
                );
                instances
            })
            .collect()
    }

    /// The glyph instances the last frame drew.
    pub fn last_glyphs(&self) -> Vec<GlyphQuad> {
        let last = *self
            .device
            .opened()
            .last()
            .expect("the lane recorded a frame");
        self.glyphs_drawn_in(last)
    }

    /// The bind group every glyph draw of the `n`-th frame binds at `group`;
    /// panics unless the frame drew glyphs, all through that one group.
    pub fn glyph_group(&self, n: usize, group: u32) -> BindGroupId {
        let buffer = self.device.opened()[n];
        let draws = self.glyph_draws_in(buffer);
        assert!(!draws.is_empty(), "frame #{n} draws glyphs");
        let bound: BTreeSet<usize> = draws.iter().map(|draw| draw.group(group).0).collect();
        assert_eq!(
            bound.len(),
            1,
            "frame #{n} binds one group {group}: {draws:?}"
        );
        draws[0].group(group)
    }

    /// The view `bind_group` binds at `binding`; panics when it binds none.
    pub fn view_at(&self, bind_group: BindGroupId, binding: u32) -> TextureViewId {
        match self.device.bound_at(bind_group, binding) {
            Some(BoundResource::View(view)) => view,
            other => panic!("{bind_group:?} binds a view at {binding}, not {other:?}"),
        }
    }

    /// The buffer the `n`-th quad pass binds whole at `group`.
    pub fn buffer_at(&self, n: usize, group: u32) -> BufferId {
        let bind_group = self
            .quad_pass(n)
            .bind_group(group)
            .unwrap_or_else(|| panic!("quad pass #{n} binds group {group}"));
        self.device.buffer_of(bind_group)
    }
}

// ─── Shared assertions ──────────────────────────────────────────────────────

/// Asserts that `recorded` is a recorded frame whose slot holds the frame's
/// one encoder, finished, with no quad drawn through it.
pub fn assert_empty_pass(device: &FakeGpu, recorded: &Recorded) {
    let pass = recorded.recorded();
    assert_eq!(pass.name, "UiPass");
    assert_eq!(
        device.opened().last(),
        Some(&pass.command_buffer),
        "the slot holds the frame's encoder"
    );
    assert_eq!(
        device.finished().last(),
        Some(&pass.command_buffer),
        "the commit finished it"
    );
    let mut drawn = device.passes_into(pass.command_buffer);
    drawn.retain(|pass| !pass.draws.is_empty());
    assert!(drawn.is_empty(), "nothing is drawn: {drawn:?}");
}

/// Where the column-major 4×4 `projection` sends the pixel `(x, y)`, in
/// normalised device coordinates.
pub fn ndc(projection: &[f32], x: f32, y: f32) -> (f32, f32) {
    assert_eq!(projection.len(), 16, "a 4×4 matrix: {projection:?}");
    let m = |row: usize, col: usize| projection[col * 4 + row];
    let clip_x = m(0, 0) * x + m(0, 1) * y + m(0, 3);
    let clip_y = m(1, 0) * x + m(1, 1) * y + m(1, 3);
    let clip_w = m(3, 0) * x + m(3, 1) * y + m(3, 3);
    (clip_x / clip_w, clip_y / clip_w)
}

/// Asserts the column-major `projection` maps the corners of a `target`-sized
/// UI onto the corners of clip space — top-left pixel to (-1, 1),
/// bottom-right to (1, -1) — and holds only finite numbers.
pub fn assert_projects_onto_clip_space(projection: &[f32], target: Extent2D) {
    let (w, h) = (target.width as f32, target.height as f32);
    for ((x, y), expected) in [
        ((0.0, 0.0), (-1.0, 1.0)),
        ((w, h), (1.0, -1.0)),
        ((w, 0.0), (1.0, 1.0)),
        ((0.0, h), (-1.0, -1.0)),
    ] {
        let got = ndc(projection, x, y);
        let close = (got.0 - expected.0).abs() < 1e-5 && (got.1 - expected.1).abs() < 1e-5;
        assert!(
            close,
            "{target:?}: pixel ({x}, {y}) -> {got:?}, expected {expected:?}"
        );
    }
    assert!(
        projection.iter().all(|v| v.is_finite()),
        "{target:?}: {projection:?}"
    );
}
