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

//! The active camera's view reaches a lane of the frame: the first view of the
//! `RenderWorld` on the frame's bus, the one the render lanes draw from.
//!
//! The probe family below is registered with the engines of these tests alone,
//! never submitted to the registry, so no other engine of this binary boots it.

use std::sync::{Arc, Mutex};

use khora_agents::lane_agent::lane_agent;
use khora_sdk::khora_core::agent::gorna::{AgentId, StrategyId};
use khora_sdk::khora_core::agent::registration::AgentRegistration;
use khora_sdk::khora_core::agent::{AgentImportance, ExecutionPhase};
use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::khora_core::gpu::DeviceCaps;
use khora_sdk::khora_core::lane::cost::{Cost, PerDevice};
use khora_sdk::khora_core::lane::family::{LaneFamily, Semantics};
use khora_sdk::khora_core::lane::guard::{InputRefusal, OutputRefusal, SourceKind};
use khora_sdk::khora_core::lane::io::{
    Declaration, InputSource, LaneInputs, LaneOutputs, OutputSink,
};
use khora_sdk::khora_core::lane::level::{Impact, Level};
use khora_sdk::khora_core::lane::{Lane, LaneError, LaneReport};
use khora_sdk::khora_core::math::{Mat4, Vec3};
use khora_sdk::khora_core::renderer::api::resource::ViewInfo;
use khora_sdk::khora_core::Runtime;
use khora_sdk::khora_data::ecs::{Camera, GlobalTransform, World};
use khora_sdk::khora_data::render::{
    extract_active_camera_view, EditorViewportOverride, ExtractedView, RenderWorld,
};
use khora_sdk::{EngineApp, EngineCore, GameWorld, InputEvent, PhaseProvider, WindowConfig};

use super::protocol::register_after_boot;
use super::render_doubles::{insert_frame_context, install_renderer, RecordingRenderer};

const POSITION: Vec3 = Vec3::new(1.0, 2.0, 5.0);

fn camera() -> Camera {
    Camera::new_perspective(std::f32::consts::FRAC_PI_4, 0.1, 100.0)
}

// ─── The probe family ───────────────────────────────────────────────────────

/// The view the probe lane would draw from, one a run; `None` when it had none.
#[derive(Clone, Default)]
pub struct SeenViews(Arc<Mutex<Vec<Option<ExtractedView>>>>);

/// The frame's scene, as `#[bus] scene: &RenderWorld` derives it, and the list
/// the lane adds its view to.
pub struct CameraInput<'f> {
    scene: &'f RenderWorld,
    seen: &'f SeenViews,
}

impl<'f> LaneInputs<'f> for CameraInput<'f> {
    fn declare(d: &mut Declaration) {
        d.read::<RenderWorld>("scene", SourceKind::Bus);
        d.read::<SeenViews>("seen", SourceKind::Resource);
    }

    fn fetch_fields(src: &mut InputSource<'f>) -> Result<Self, InputRefusal> {
        Ok(Self {
            scene: src.view("scene")?,
            seen: src.entry("seen", SourceKind::Resource)?,
        })
    }
}

/// No output: what the lane reads goes to [`SeenViews`].
pub struct NoOutputs;

impl<'f> LaneOutputs<'f> for NoOutputs {
    fn declare(_d: &mut Declaration) {}

    fn open(_sink: &mut OutputSink<'f>) -> Result<Self, LaneError> {
        Ok(Self)
    }

    fn commit(self, _sink: &mut OutputSink<'f>) -> Result<(), OutputRefusal> {
        Ok(())
    }
}

/// A family whose lane says which camera the frame handed it.
pub struct CameraProbeFamily;

impl LaneFamily for CameraProbeFamily {
    const NAME: &'static str = "camera probe";
    const AGENT: AgentId = AgentId::new("camera probe");
    const SEMANTICS: Semantics = Semantics::Presentation;
    type Outputs<'f> = NoOutputs;
}

const LEVELS: &[Level] = &[Level {
    id: StrategyId::Balanced,
    name: "probe",
    impact: Impact::None,
    memory: PerDevice {
        cpu: 0,
        gpu: 0,
        npu: 0,
        other: 0,
    },
}];

/// Says which camera it was handed.
#[derive(Default)]
pub struct CameraProbeLane;

impl Lane for CameraProbeLane {
    type Family = CameraProbeFamily;
    type Inputs<'f> = CameraInput<'f>;

    fn levels(&self) -> &[Level] {
        LEVELS
    }

    fn cost(&self, _level: usize, _inputs: &CameraInput<'_>) -> Cost {
        Cost::default()
    }

    fn record(
        &mut self,
        _level: usize,
        inputs: &mut CameraInput<'_>,
        _out: &mut NoOutputs,
    ) -> Result<LaneReport, LaneError> {
        let mut seen = inputs.seen.0.lock().expect("the views seen");
        seen.push(inputs.scene.views.first().cloned());
        Ok(LaneReport::default())
    }
}

static CAMERA_PROBE: AgentRegistration = khora_sdk::khora_core::register_agent! {
    family: CameraProbeFamily,
    phase: ExecutionPhase::OUTPUT,
    importance: AgentImportance::Important,
    after: [],
    fixed_step: None,
    lanes: [CameraProbeLane],
};

// ─── An engine with one camera ──────────────────────────────────────────────

/// An application with one active camera.
struct OneCamera {
    spawned: Arc<Mutex<Option<EntityId>>>,
}

impl PhaseProvider for OneCamera {}
impl EngineApp for OneCamera {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        OneCamera {
            spawned: Arc::default(),
        }
    }
    fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
        let entity = world.spawn((GlobalTransform::at_position(POSITION), camera()));
        *self.spawned.lock().expect("the camera id") = Some(entity);
    }
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// An engine drawing [`OneCamera`] into a 1024×768 target, the probe family
/// among its own.
struct Filmed {
    engine: EngineCore<OneCamera>,
    camera: EntityId,
    seen: SeenViews,
}

impl Filmed {
    /// Boots the engine over `runtime`, to which it adds the renderer.
    fn over(mut runtime: Runtime) -> Self {
        insert_frame_context(&mut runtime);
        let renderer = RecordingRenderer::into_target(1024, 768);
        install_renderer(&mut runtime, renderer);
        let seen = SeenViews::default();
        runtime.resources.insert(seen.clone());

        let spawned = Arc::new(Mutex::new(None));
        let mut engine = EngineCore::<OneCamera>::new();
        engine.bootstrap(
            OneCamera {
                spawned: Arc::clone(&spawned),
            },
            runtime,
        );
        let probe = lane_agent(&CAMERA_PROBE, &DeviceCaps::default());
        register_after_boot(&engine, Arc::new(Mutex::new(probe)), 1.0);
        let camera = spawned
            .lock()
            .expect("the camera id")
            .expect("setup spawned the camera");
        Self {
            engine,
            camera,
            seen,
        }
    }

    /// Replaces the scene camera's values.
    fn set_camera(&mut self, camera: Camera) {
        self.engine
            .game_world_mut()
            .expect("a game world")
            .inner_world_mut()
            .set_component(self.camera, camera);
    }

    /// Runs one frame, and returns the view its lane read.
    fn frame(&mut self) -> Option<ExtractedView> {
        self.seen.0.lock().expect("the views seen").clear();
        let runtime = Arc::clone(self.engine.runtime());
        self.engine.tick_with_runtime(runtime);
        let mut seen = self.seen.0.lock().expect("the views seen");
        assert_eq!(seen.len(), 1, "the lane runs once a frame");
        seen.remove(0)
    }
}

/// **The view a lane draws from is the active camera's.**
///
/// Each frame into a 1024×768 target, the lane reads the active camera's view,
/// projected at 4:3. Once the camera's values make no image, the next frame's
/// lane reads no view.
#[test]
fn the_camera_view_follows_the_active_camera() {
    let mut reference = World::new();
    reference.spawn((GlobalTransform::at_position(POSITION), camera()));
    let expected = extract_active_camera_view(&reference, 1024.0 / 768.0)
        .expect("an active camera")
        .expect("a usable camera");
    let mut filmed = Filmed::over(Runtime::new());

    for frame in 1..=2 {
        let view = filmed.frame().expect("the active camera's view");
        assert_eq!(
            view.view_proj,
            expected.view_projection_matrix(),
            "frame {frame}: the camera's view, projected at the target's 4:3"
        );
        assert_eq!(
            view.position, POSITION,
            "frame {frame}: the camera's position"
        );
    }

    let mut unusable = camera();
    unusable.z_near = 0.0;
    filmed.set_camera(unusable);
    let view = filmed.frame();
    assert!(
        view.is_none(),
        "a camera whose values make no image gives no view: {view:?}"
    );
}

/// **With no active scene camera, a lane draws from the tool's camera.**
///
/// A tool (the editor) sets its camera with
/// `EditorViewportOverride::set_camera`. An active scene camera wins over it;
/// once no camera is active, the lane reads the tool's. An active camera whose
/// values make no image gives no view, and the tool's does not stand in for it.
#[test]
fn the_tool_camera_stands_in_when_no_scene_camera_is_active() {
    let tool_camera = ViewInfo::new(
        Mat4::from_translation(Vec3::new(7.0, -3.0, -9.0)),
        Mat4::from_scale(Vec3::new(2.0, 2.0, 1.0)),
        Vec3::new(-7.0, 3.0, 9.0),
    );
    let tool = EditorViewportOverride::new();
    tool.set_camera(Some(tool_camera.clone()));
    let mut runtime = Runtime::new();
    runtime.resources.insert(tool);
    let mut filmed = Filmed::over(runtime);

    let view = filmed.frame().expect("the scene camera's view");
    assert_eq!(
        view.position, POSITION,
        "an active scene camera wins over the tool's"
    );

    let mut inactive = camera();
    inactive.is_active = false;
    filmed.set_camera(inactive);
    let view = filmed.frame().expect("the tool camera's view");
    assert_eq!(
        view.position, tool_camera.camera_position,
        "with no scene camera active, the lane draws from the tool's"
    );
    assert_eq!(view.view_proj, tool_camera.view_projection_matrix());

    let mut unusable = camera();
    unusable.z_near = 0.0;
    filmed.set_camera(unusable);
    let view = filmed.frame();
    assert!(
        view.is_none(),
        "the tool's camera does not stand in for an unusable active one: {view:?}"
    );
}
