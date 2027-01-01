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

//! The scenes and frames the skybox lane's tests share, on a fake GPU.
//!
//! The IBL bake runs aside on the lane's GPU, over a pipeline system of its
//! own, so a test sees the lane's objects alone.
//!
//! A frame is what the engine hands the lane: the `RenderWorld` on the bus,
//! stamped for the frame, the frame's `Target`, a runtime holding the
//! `IblBaker`, and an `OutputSink` whose pass opens on the lane's GPU.

use khora_core::gpu::GpuSetup;
use khora_core::lane::erased::{AnyLane, Erased, LaneRun, RunOutcome};
use khora_core::lane::io::{FrameId, InputSource, OutputSink, Target, TargetKey};
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::math::{Extent2D, Mat4, Vec3};
use khora_core::renderer::api::command::CommandBufferId;
use khora_core::renderer::api::ibl::IblGpuBindings;
use khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_core::Runtime;
use khora_data::render::{ExtractedView, PassDescriptor, RenderWorld, ResourceId, SkyboxPassSlot};
use khora_data::{IblBaker, IblSource};
use khora_lanes::skybox::SkyboxLane;
use khora_testkit::{FakeGpu, FakePipelines};

/// The skybox lane's one level.
pub const LEVEL: usize = 0;

/// The shader the skybox pipeline is composed from.
pub const SKYBOX_SHADER: &str = "khora::pipelines::skybox";

/// The frame's colour attachment, made by the renderer, not the lane.
pub const COLOR_VIEW: TextureViewId = TextureViewId(9_000_001);
/// The frame's depth attachment, made by the renderer, not the lane.
pub const DEPTH_VIEW: TextureViewId = TextureViewId(9_000_002);

// ─── Scenes ─────────────────────────────────────────────────────────────────

/// An invertible view-projection: a translation by `(k, 2k, 3k)`.
pub fn view_proj(k: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(k, 2.0 * k, 3.0 * k))
}

/// A target of `width`×`height` pixels, its colour in `color` and its depth,
/// when `depth` names a format, in that format.
pub fn target(
    width: u32,
    height: u32,
    color: TextureFormat,
    depth: Option<TextureFormat>,
) -> Target {
    Target {
        color: COLOR_VIEW,
        depth: depth.map(|_| DEPTH_VIEW),
        size: Extent2D { width, height },
        key: TargetKey {
            color,
            depth,
            samples: 1,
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

/// What a frame hands the lane: the views on the bus, the target, and the
/// runtime holding the IBL bake.
pub struct Scene {
    pub render_world: RenderWorld,
    pub target: Option<Target>,
    pub runtime: Runtime,
    /// The bake's bindings, when the bake ran.
    pub env: Option<IblGpuBindings>,
}

impl Scene {
    /// A scene seen from one camera at `(1, 2, 3)` through [`view_proj`]`(1)`,
    /// drawn into [`default_target`], the runtime holding `baker`.
    pub fn with_baker(baker: IblBaker) -> Self {
        let env = baker.bindings();
        let mut runtime = Runtime::new();
        runtime.resources.insert(baker);
        let mut render_world = RenderWorld::new();
        render_world.views.push(ExtractedView {
            view_proj: view_proj(1.0),
            position: Vec3::new(1.0, 2.0, 3.0),
        });
        Self {
            render_world,
            target: Some(default_target()),
            runtime,
            env,
        }
    }

    /// A scene whose runtime holds no IBL bake at all.
    pub fn without_a_baker() -> Self {
        let mut scene = Self::with_baker(IblBaker::new());
        scene.runtime = Runtime::new();
        scene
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

    /// The environment cube the bake published.
    pub fn env_cube(&self) -> TextureViewId {
        self.env.expect("the scene's bake ran").env_cube
    }
}

// ─── A frame ────────────────────────────────────────────────────────────────

/// The skybox pass one record closed, as its slot held it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedPass {
    pub name: &'static str,
    pub reads: Vec<ResourceId>,
    pub writes: Vec<ResourceId>,
    pub command_buffer: CommandBufferId,
}

impl ClosedPass {
    fn from_slot(slot: SkyboxPassSlot) -> Option<Self> {
        slot.0.map(|pass| {
            let PassDescriptor {
                name,
                reads,
                writes,
            } = pass.descriptor;
            Self {
                name,
                reads,
                writes,
                command_buffer: pass.command_buffer,
            }
        })
    }
}

/// What one record gave back.
pub struct Recorded {
    /// The run as the agent sees it.
    pub run: LaneRun,
    /// The committed skybox pass; `None` when the slot holds none.
    pub pass: Option<ClosedPass>,
}

impl Recorded {
    /// Panics unless the lane recorded and its pass was committed.
    pub fn recorded(&self) -> &ClosedPass {
        match &self.run.outcome {
            RunOutcome::Recorded(_) => {}
            other => panic!("the skybox lane did not record: {other:?}"),
        }
        self.pass
            .as_ref()
            .expect("a recorded run closes the skybox pass into its slot")
    }
}

/// One skybox lane, kept across frames, on a fake GPU.
pub struct Sky {
    lane: Erased<SkyboxLane>,
    pub device: FakeGpu,
    pub pipelines: FakePipelines,
    frame: u64,
}

impl Sky {
    pub fn new() -> Self {
        Self {
            lane: Erased::new(SkyboxLane::default()),
            device: FakeGpu::new(),
            pipelines: FakePipelines::default(),
            frame: 0,
        }
    }

    /// The lane, erased as its agent holds it.
    pub fn lane(&self) -> &dyn AnyLane {
        &self.lane
    }

    /// An IBL bake of the procedural sky, run on the lane's device: what the
    /// `ibl_bake` `DataSystem` publishes before the skybox draws.
    pub fn bake(&self) -> IblBaker {
        let baker = IblBaker::new();
        self.device.aside(|| {
            baker.ensure_baked(
                &self.device,
                &FakePipelines::default(),
                Vec3::new(0.3, 1.0, 0.2),
                &IblSource::procedural(),
            )
        });
        assert!(
            baker.bindings().is_some(),
            "the bake ran and published its bindings"
        );
        baker
    }

    /// A scene seen from one camera, drawn into the default target, its sky
    /// baked on the lane's device.
    pub fn scene(&self) -> Scene {
        Scene::with_baker(self.bake())
    }

    /// Records the next frame over `scene`.
    pub fn record(&mut self, scene: &Scene) -> Recorded {
        self.frame += 1;
        let frame = FrameId(self.frame);
        let mut bus = LaneBus::new();
        bus.set_frame(frame);
        bus.publish(scene.render_world.clone());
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
                .contains::<SkyboxPassSlot>()
                .then(|| ClosedPass::from_slot(deck.take::<SkyboxPassSlot>()))
                .flatten(),
        }
    }

    /// Shuts the lane down on its device.
    pub fn shut_down(&mut self) {
        let mut gpu = GpuSetup::new(&self.device).with_pipelines(&self.pipelines);
        self.lane.shutdown(&mut gpu);
    }
}
