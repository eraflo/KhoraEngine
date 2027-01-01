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

//! The scenes and frames the overlay lanes' tests share, on a fake GPU.
//!
//! A frame is what the engine hands an overlay lane: the `RenderWorld` and
//! the three overlay Views on the bus, stamped for the frame, the frame's
//! `Target`, a runtime holding the `AssetStore`, and an `OutputSink` whose
//! pass opens on the lane's GPU.

use std::marker::PhantomData;

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::gpu::GpuSetup;
use khora_core::lane::erased::{AnyLane, Erased, LaneRun, RunOutcome};
use khora_core::lane::io::{FrameId, InputSource, OutputSink, PassSlot, Target, TargetKey};
use khora_core::lane::Lane;
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::math::{AffineTransform, Extent2D, LinearRgba, Mat4, Vec3};
use khora_core::renderer::api::command::CommandBufferId;
use khora_core::renderer::api::gpu_scene::GpuMesh;
use khora_core::renderer::api::pipeline::enums::PrimitiveTopology;
use khora_core::renderer::api::resource::{BufferId, IndexFormat, TextureFormat, TextureViewId};
use khora_core::sync::RwLockExt;
use khora_core::ui::editor::GizmoLineInstance;
use khora_core::Runtime;
use khora_data::render::{
    ExtractedMesh, ExtractedView, GizmoFrame, GizmoPassSlot, GizmoView, GridConfig, GridPassSlot,
    GridView, PassContribution, PassDescriptor, RenderWorld, ResourceId, WireframeConfig,
    WireframePassSlot, WireframeView,
};
use khora_data::AssetStore;
use khora_lanes::overlay::{GizmoLane, GridLane, WireframeLane};
use khora_testkit::{FakeGpu, FakePipelines};

/// Each overlay lane's one level.
pub const LEVEL: usize = 0;

/// The shader the grid pipeline is composed from.
pub const GRID_SHADER: &str = "khora::pipelines::grid";
/// The shader the wireframe pipeline is composed from.
pub const WIREFRAME_SHADER: &str = "khora::pipelines::wireframe";
/// The shader the gizmo pipeline is composed from.
pub const GIZMO_SHADER: &str = "khora::pipelines::gizmo";

/// The frame's colour attachment, made by the renderer, not the lane.
pub const COLOR_VIEW: TextureViewId = TextureViewId(9_000_001);
/// The frame's depth attachment, made by the renderer, not the lane.
pub const DEPTH_VIEW: TextureViewId = TextureViewId(9_000_002);

/// First id of the meshes' own buffers, uploaded before the lane ran: never
/// an id the lane's GPU hands out.
const MESH_BUFFER_IDS: usize = 8_000_000;

// ─── Scenes ─────────────────────────────────────────────────────────────────

/// An invertible view-projection: a translation by `(k, 2k, 3k)`.
pub fn view_proj(k: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(k, 2.0 * k, 3.0 * k))
}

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
/// depth.
pub fn default_target() -> Target {
    target(
        800,
        600,
        TextureFormat::Rgba8UnormSrgb,
        Some(TextureFormat::Depth32Float),
    )
}

/// A gizmo line from the origin along `x` by `k`, coloured by `k`.
pub fn line(k: f32) -> GizmoLineInstance {
    GizmoLineInstance::new(Vec3::ZERO, Vec3::new(k, 0.0, 0.0), [k, 0.0, 0.0, 1.0])
}

/// One mesh of a scene, as the wireframe should draw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshBuffers {
    pub vertex: BufferId,
    pub index: BufferId,
    pub index_count: u32,
}

/// What a frame hands an overlay lane: the views and the three overlay Views
/// on the bus, the target, and the runtime holding the asset store.
pub struct Scene {
    pub render_world: RenderWorld,
    pub grid: GridView,
    pub wireframe: WireframeView,
    pub gizmos: GizmoView,
    pub target: Option<Target>,
    pub runtime: Runtime,
    meshes: usize,
}

impl Scene {
    /// A scene seen from one camera at `(1, 2, 3)` through [`view_proj`]`(1)`,
    /// drawn into [`default_target`]: the grid and the wireframe on, one
    /// gizmo line, no mesh, an empty asset store.
    pub fn new() -> Self {
        let mut runtime = Runtime::new();
        runtime.resources.insert(AssetStore::new());
        let mut render_world = RenderWorld::new();
        render_world.views.push(ExtractedView {
            view_proj: view_proj(1.0),
            position: Vec3::new(1.0, 2.0, 3.0),
        });
        Self {
            render_world,
            grid: GridView(GridConfig { enabled: true }),
            wireframe: WireframeView(WireframeConfig {
                enabled: true,
                ..WireframeConfig::default()
            }),
            gizmos: GizmoView(GizmoFrame {
                lines: vec![line(1.0)],
            }),
            target: Some(default_target()),
            runtime,
            meshes: 0,
        }
    }

    /// The same scene with the grid switched `on` or off.
    pub fn with_grid(mut self, on: bool) -> Self {
        self.grid = GridView(GridConfig { enabled: on });
        self
    }

    /// The same scene with the wireframe switched `on` or off.
    pub fn with_wireframe(mut self, on: bool) -> Self {
        self.wireframe.0.enabled = on;
        self
    }

    /// The same scene with the wireframe drawn in `color`, `width` wide.
    pub fn with_wireframe_style(mut self, color: LinearRgba, width: f32) -> Self {
        self.wireframe.0.line_color = color;
        self.wireframe.0.line_width = width;
        self
    }

    /// The same scene with these gizmo lines, and no other.
    pub fn with_lines(mut self, lines: Vec<GizmoLineInstance>) -> Self {
        self.gizmos = GizmoView(GizmoFrame { lines });
        self
    }

    /// The same scene with `count` gizmo lines.
    pub fn with_line_count(self, count: usize) -> Self {
        self.with_lines((0..count).map(|k| line(k as f32 + 1.0)).collect())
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

    /// The same scene with no view.
    pub fn without_views(mut self) -> Self {
        self.render_world.views.clear();
        self
    }

    /// The same scene seen only through `view_proj`, from `position`.
    pub fn seen_through(mut self, view_proj: Mat4, position: Vec3) -> Self {
        self.render_world.views = vec![ExtractedView {
            view_proj,
            position,
        }];
        self
    }

    /// The same scene with a second view after the first.
    pub fn with_second_view(mut self, view_proj: Mat4, position: Vec3) -> Self {
        self.render_world.views.push(ExtractedView {
            view_proj,
            position,
        });
        self
    }

    /// The same scene whose runtime holds no asset store.
    pub fn without_the_asset_store(mut self) -> Self {
        self.runtime = Runtime::new();
        self
    }

    /// The same scene with one more mesh at `at`, of `index_count` indices,
    /// uploaded to the GPU when `uploaded`. Returns the buffers it was
    /// uploaded to (made up when it was not).
    pub fn add_mesh(&mut self, at: Vec3, index_count: u32, uploaded: bool) -> MeshBuffers {
        self.meshes += 1;
        let buffers = MeshBuffers {
            vertex: BufferId(MESH_BUFFER_IDS + 2 * self.meshes),
            index: BufferId(MESH_BUFFER_IDS + 2 * self.meshes + 1),
            index_count,
        };
        let uuid = AssetUUID::new();
        if uploaded {
            let gpu_mesh = AssetHandle::new(GpuMesh {
                vertex_buffer: buffers.vertex,
                index_buffer: buffers.index,
                index_count,
                index_format: IndexFormat::Uint32,
                primitive_topology: PrimitiveTopology::TriangleList,
            });
            self.runtime
                .resources
                .get::<AssetStore>()
                .expect("the scene's runtime holds the asset store")
                .store::<GpuMesh>()
                .write_recovered()
                .insert(uuid, gpu_mesh);
        }
        self.render_world.meshes.push(ExtractedMesh {
            transform: AffineTransform::from_translation(at),
            mesh: uuid,
            material: None,
            mirrored: false,
        });
        buffers
    }

    /// The same scene with `count` uploaded meshes, the `k`-th at `(k, 0, 0)`
    /// with `3 * k` indices.
    pub fn with_meshes(mut self, count: usize) -> Self {
        for k in 1..=count {
            self.add_mesh(Vec3::new(k as f32, 0.0, 0.0), 3 * k as u32, true);
        }
        self
    }
}

// ─── A frame ────────────────────────────────────────────────────────────────

/// A pass slot of one of the overlays: the contribution it holds.
pub trait OverlaySlot: PassSlot {
    /// Takes the closed pass out of the slot.
    fn contribution(self) -> Option<PassContribution>;
}

impl OverlaySlot for GridPassSlot {
    fn contribution(self) -> Option<PassContribution> {
        self.0
    }
}

impl OverlaySlot for WireframePassSlot {
    fn contribution(self) -> Option<PassContribution> {
        self.0
    }
}

impl OverlaySlot for GizmoPassSlot {
    fn contribution(self) -> Option<PassContribution> {
        self.0
    }
}

/// The pass one record closed, as its slot held it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedPass {
    pub name: &'static str,
    pub reads: Vec<ResourceId>,
    pub writes: Vec<ResourceId>,
    pub command_buffer: CommandBufferId,
}

impl ClosedPass {
    fn from(contribution: PassContribution) -> Self {
        let PassDescriptor {
            name,
            reads,
            writes,
        } = contribution.descriptor;
        Self {
            name,
            reads,
            writes,
            command_buffer: contribution.command_buffer,
        }
    }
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
            other => panic!("the overlay lane did not record: {other:?}"),
        }
        self.pass
            .as_ref()
            .expect("a recorded run closes the overlay pass into its slot")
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
}

/// One overlay lane `L`, closing into slot `S`, kept across frames, on a
/// fake GPU.
pub struct Overlay<L: Lane, S: OverlaySlot> {
    lane: Erased<L>,
    pub device: FakeGpu,
    pub pipelines: FakePipelines,
    frame: u64,
    slot: PhantomData<S>,
}

/// The grid lane on a fake GPU.
pub type Grid = Overlay<GridLane, GridPassSlot>;
/// The wireframe lane on a fake GPU.
pub type Wireframe = Overlay<WireframeLane, WireframePassSlot>;
/// The gizmo lane on a fake GPU.
pub type Gizmos = Overlay<GizmoLane, GizmoPassSlot>;

impl<L: Lane + Default, S: OverlaySlot> Overlay<L, S> {
    pub fn new() -> Self {
        Self {
            lane: Erased::new(L::default()),
            device: FakeGpu::new(),
            pipelines: FakePipelines::default(),
            frame: 0,
            slot: PhantomData,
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
        bus.publish(scene.render_world.clone());
        bus.publish(scene.grid.clone());
        bus.publish(scene.wireframe.clone());
        bus.publish(scene.gizmos.clone());
        let mut deck = OutputDeck::new();
        let run = {
            let mut inputs = InputSource::new(frame, &bus, &scene.runtime);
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
                .contains::<S>()
                .then(|| deck.take::<S>().contribution())
                .flatten()
                .map(ClosedPass::from),
        }
    }

    /// Shuts the lane down on its device.
    pub fn shut_down(&mut self) {
        let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
        self.lane.shutdown(&mut gpu);
    }
}

// ─── Shared assertions ──────────────────────────────────────────────────────

/// Asserts that `recorded` is a recorded frame whose slot holds the frame's
/// one encoder, with nothing drawn through it.
pub fn assert_empty_pass(device: &FakeGpu, recorded: &Recorded) {
    assert!(
        matches!(recorded.run.outcome, RunOutcome::Recorded(_)),
        "a frame with nothing to draw is still recorded: {:?}",
        recorded.run.outcome
    );
    let pass = recorded.recorded();
    assert_eq!(
        device.opened(),
        [pass.command_buffer],
        "the slot holds the frame's one encoder"
    );
    assert_eq!(
        device.finished(),
        [pass.command_buffer],
        "the commit finished it"
    );
    assert!(
        device.draws().is_empty(),
        "nothing is drawn: {:?}",
        device.passes()
    );
}

/// A view-projection and a position, as a camera uniform block holds them:
/// the matrix column by column, then the position and a 1.
pub fn camera_block(view_proj: Mat4, position: Vec3) -> Vec<f32> {
    view_proj
        .to_cols_array_2d()
        .iter()
        .flatten()
        .copied()
        .chain([position.x, position.y, position.z, 1.0])
        .collect()
}
