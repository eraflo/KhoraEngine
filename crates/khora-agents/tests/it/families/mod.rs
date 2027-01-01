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

//! The tests of each family that need the `LaneAgent`, the scheduler or a
//! GPU, one folder per family, and what those tests share: a family's
//! registration, its agent, the runtime of the families that draw, one run.
//!
//! What every registration says, and the boot that checks it, is asserted
//! here in one table each. What the lanes declare is in `contention_test`,
//! what the agents offer in `agent_negotiation_snapshot_test`.

pub mod audio;
pub mod loading;
pub mod physics;
pub mod render;
pub mod script;
pub mod shadows;
pub mod ui;

use std::any::TypeId;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_agents::lane_agent::{lane_agent, run_frame, LaneAgent};
use khora_agents::registered_agent::{lane_agents, registered_agents};
use khora_core::agent::gorna::{AgentId, StrategyId};
use khora_core::agent::registration::{check_registrations, AgentRegistration, BootError};
use khora_core::agent::{Agent, AgentImportance, DependencyKind, ExecutionPhase};
use khora_core::gpu::DeviceCaps;
use khora_core::lane::family::Semantics;
use khora_core::lane::io::FrameId;
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::physics::PhysicsSettings;
use khora_core::renderer::api::frame::FrameContext;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::{EngineContext, Runtime};
use khora_data::render::{
    GizmoFrame, GizmoView, GridConfig, GridView, RenderWorld, WireframeConfig, WireframeView,
};
use khora_data::ui::{GlyphAtlas, UiImageAtlas, UiScene};
use khora_data::{AssetStore, IblBaker};
use khora_lanes::audio::AudioFamily;
use khora_lanes::loading::LoadingFamily;
use khora_lanes::overlay::{GizmoFamily, GridFamily, WireframeFamily};
use khora_lanes::physics::PhysicsFamily;
use khora_lanes::render::RenderFamily;
use khora_lanes::script::{ScriptFamily, ScriptRuntime};
use khora_lanes::shadows::ShadowsFamily;
use khora_lanes::skybox::SkyboxFamily;
use khora_lanes::ui::UiFamily;
use khora_testkit::{FakeGpu, FakePipelines};

use crate::lane_agent::fixtures::place_step;
use crate::protocol::said;

/// A device that has storage buffers, runs compute shaders and views a
/// texture in other formats: no lane leaves a menu.
pub const EVERY_CAP: DeviceCaps = DeviceCaps {
    storage_buffers: true,
    compute: true,
    view_formats: true,
};

/// Returns the registrations `khora-lanes` submits, as the engine collects
/// them. This binary also holds families the `LaneAgent`'s own tests submit,
/// one of them under the `script` id.
fn shipped_registrations() -> impl Iterator<Item = &'static AgentRegistration> {
    (registered_agents().into_iter())
        .filter(|registration| registration.module.starts_with("khora_lanes::"))
}

/// Returns the registration of the shipped family whose agent is `id`;
/// panics unless it was submitted exactly once.
pub fn registration_of(id: &str) -> &'static AgentRegistration {
    let found: Vec<_> = shipped_registrations()
        .filter(|registration| registration.agent.name() == id)
        .collect();
    match found.as_slice() {
        [one] => one,
        found => panic!("the `{id}` agent is registered {} times", found.len()),
    }
}

/// Returns the agent `id` as the engine builds it from its registration, on
/// a device that can do nothing more than it must.
pub fn agent_of(id: &str) -> LaneAgent {
    agent_on(id, &DeviceCaps::default())
}

/// Returns the agent `id` as the engine builds it from its registration, on
/// a device of `caps`.
pub fn agent_on(id: &str, caps: &DeviceCaps) -> LaneAgent {
    lane_agent(registration_of(id), caps)
}

/// Returns a runtime as the engine fills it for the families that draw,
/// between two frames: the device among the backends, the pipeline system and
/// everything their lanes read — and no `FrameContext`, which the windowing
/// driver inserts once a frame begins.
pub fn drawing_runtime(device: &Arc<FakeGpu>) -> Runtime {
    let mut runtime = Runtime::new();
    runtime
        .backends
        .insert(Arc::clone(device) as Arc<dyn GraphicsDevice>);
    runtime
        .resources
        .insert(Arc::new(FakePipelines::default()) as Arc<dyn PipelineSystem>);
    runtime.resources.insert(AssetStore::new());
    runtime.resources.insert(IblBaker::new());
    runtime.resources.insert(Arc::new(UiImageAtlas::new()));
    runtime.resources.insert(Arc::new(GlyphAtlas::default()));
    runtime
}

/// Runs `agent` once over `bus` into `deck`, as the scheduler runs it: with
/// the agent's own declaration and no world.
pub fn run_once(
    agent: &mut LaneAgent,
    runtime: &Arc<Runtime>,
    bus: &LaneBus,
    deck: &mut OutputDeck,
) {
    let permit = agent.contention();
    let id = agent.id();
    let mut context = EngineContext::for_agent(Arc::clone(runtime), bus, deck, &permit, Some(id));
    run_frame(agent, &mut context);
}

// ─── The registrations ──────────────────────────────────────────────────────

/// What one family's registration says.
struct Registered {
    agent: &'static str,
    family: TypeId,
    family_name: &'static str,
    semantics: Semantics,
    phase: ExecutionPhase,
    importance: AgentImportance,
    after: &'static [&'static str],
    fixed_step: Option<Duration>,
    default_level: Option<StrategyId>,
    lanes: &'static [&'static str],
}

impl Registered {
    /// Returns a family of one lane that presents, runs every frame after no
    /// other agent, and names no default level: what most of them are.
    fn of<F: 'static>(
        agent: &'static str,
        phase: ExecutionPhase,
        importance: AgentImportance,
        lanes: &'static [&'static str],
    ) -> Self {
        Self {
            agent,
            family: TypeId::of::<F>(),
            family_name: agent,
            semantics: Semantics::Presentation,
            phase,
            importance,
            after: &[],
            fixed_step: None,
            default_level: None,
            lanes,
        }
    }
}

/// Returns what every family's registration says.
///
/// Physics, the scripts and the loads are exact: no budget may change what
/// they compute.
/// The sky and the overlays run after the renderer, whose colour and depth
/// their passes load; the UI waits on nobody, the pass order puts it over the
/// scene. The sky and the UI weigh more than the overlays, which are debug
/// and editor views.
fn every_registration() -> Vec<Registered> {
    use AgentImportance::{Critical, Important, Optional};
    use ExecutionPhase as Phase;
    vec![
        Registered::of::<AudioFamily>("audio", Phase::TRANSFORM, Important, &["SpatialMixingLane"]),
        Registered {
            semantics: Semantics::Exact,
            fixed_step: Some(PhysicsSettings::default().step),
            ..Registered::of::<PhysicsFamily>(
                "physics",
                Phase::TRANSFORM,
                Critical,
                &["StandardPhysicsLane"],
            )
        },
        Registered {
            semantics: Semantics::Exact,
            default_level: Some(StrategyId::Balanced),
            ..Registered::of::<ScriptFamily>(
                "script",
                Phase::TRANSFORM,
                Critical,
                &["BudgetedScriptLane"],
            )
        },
        Registered::of::<ShadowsFamily>("shadows", Phase::OBSERVE, Important, &["ShadowsLane"]),
        Registered {
            family_name: "render",
            default_level: Some(StrategyId::Balanced),
            ..Registered::of::<RenderFamily>(
                "renderer",
                Phase::OUTPUT,
                Critical,
                &["SimpleUnlitLane", "LitForwardLane", "ForwardPlusLane"],
            )
        },
        Registered {
            after: &["renderer"],
            ..Registered::of::<SkyboxFamily>("skybox", Phase::OUTPUT, Important, &["SkyboxLane"])
        },
        Registered {
            after: &["renderer"],
            ..Registered::of::<GridFamily>("grid", Phase::OUTPUT, Optional, &["GridLane"])
        },
        Registered {
            after: &["renderer"],
            ..Registered::of::<WireframeFamily>(
                "wireframe",
                Phase::OUTPUT,
                Optional,
                &["WireframeLane"],
            )
        },
        Registered {
            after: &["renderer"],
            ..Registered::of::<GizmoFamily>("gizmo", Phase::OUTPUT, Optional, &["GizmoLane"])
        },
        Registered::of::<UiFamily>("ui", Phase::OUTPUT, Important, &["UiLane"]),
        // Rush until a quote exists.
        Registered {
            semantics: Semantics::Exact,
            default_level: Some(StrategyId::HighPerformance),
            ..Registered::of::<LoadingFamily>(
                "loading",
                Phase::BACKGROUND,
                Optional,
                &["RushLane", "PacedLane"],
            )
        },
    ]
}

/// **Each family registers by submitting**, once, as the table says; and no
/// family of `khora-lanes` is missing from the table.
#[test]
fn each_family_is_registered_once_as_the_table_says() {
    let table = every_registration();
    for expected in &table {
        let id = expected.agent;
        let found = registration_of(id);
        assert_eq!(found.family, expected.family, "{id}: its family");
        assert_eq!(found.family_name, expected.family_name, "{id}");
        assert_eq!(found.semantics, expected.semantics, "{id}");
        assert_eq!(found.phase, expected.phase, "{id}");
        assert_eq!(found.importance, expected.importance, "{id}");
        let after: Vec<&str> = found.after.iter().map(AgentId::name).collect();
        assert_eq!(after, expected.after, "{id}: what it runs after");
        assert_eq!(found.fixed_step, expected.fixed_step, "{id}: its step");
        assert_eq!(found.default_level, expected.default_level, "{id}");
        let lanes: Vec<&str> = (found.lanes.iter())
            .map(|make| make().name().rsplit("::").next().unwrap_or_default())
            .collect();
        assert_eq!(lanes, expected.lanes, "{id}: its lanes");
    }

    let shipped: Vec<_> = shipped_registrations().map(|r| r.family_name).collect();
    assert_eq!(shipped.len(), table.len(), "in the table: {shipped:?}");
    assert_eq!(
        registration_of("renderer").agent,
        khora_lanes::render::RENDERER
    );
    assert_eq!(registration_of("script").agent, khora_core::script::SCRIPT);
}

/// **Each agent tells the scheduler what its registration says**: its phase,
/// its importance, one hard dependency per agent it runs after, and the step
/// its place holds.
#[test]
fn each_agent_runs_where_its_registration_says() {
    for expected in every_registration() {
        let id = expected.agent;
        let agent = agent_of(id);
        let timing = agent.execution_timing();
        assert_eq!(timing.phase, expected.phase, "{id}");
        assert_eq!(timing.importance, expected.importance, "{id}");
        let after: Vec<&str> = (timing.dependencies.iter())
            .map(|dependency| dependency.target.name())
            .collect();
        assert_eq!(after, expected.after, "{id}: what it waits on");
        assert!(
            (timing.dependencies.iter())
                .all(|dependency| matches!(dependency.kind, DependencyKind::Hard)),
            "{id}: hard dependencies"
        );
        assert_eq!(place_step(&agent), expected.fixed_step, "{id}: its step");
    }
}

// ─── Boot ───────────────────────────────────────────────────────────────────

/// Returns a runtime holding what `fill` puts in it.
fn holding(fill: impl FnOnce(&mut Runtime)) -> Runtime {
    let mut runtime = Runtime::new();
    fill(&mut runtime);
    runtime
}

/// Returns a runtime holding what the scene's lanes read — the asset store
/// and the IBL bake — and no device, as a headless boot has none.
pub fn headless_scene() -> Runtime {
    holding(|runtime| {
        runtime.resources.insert(AssetStore::new());
        runtime.resources.insert(IblBaker::new());
    })
}

/// **Each family boots on what its lanes read**, after the families it
/// needs: the check accepts them, and one agent is built from each. Nothing
/// it holds is drawn with — no device, no pipeline system — and no
/// `FrameContext` is there: the driver inserts it once a frame begins, and
/// boot does not ask for it.
#[test]
fn each_family_boots_on_what_its_lanes_read() {
    let (provider, _steps) = physics::fixtures::ScriptedProvider::new(Vec::new(), 0);
    let boots: [(&[&str], Runtime); 10] = [
        (
            &["audio"],
            audio::runtime_with(Arc::new(audio::CountingMix::default())),
        ),
        (
            &["physics"],
            physics::fixtures::physics_runtime(&provider.shared()),
        ),
        (
            &["script"],
            script::fixtures::runtime_with(&Arc::new(Mutex::new(ScriptRuntime::new()))),
        ),
        (
            &["shadows"],
            holding(|runtime| runtime.resources.insert(AssetStore::new())),
        ),
        (&["shadows", "renderer"], headless_scene()),
        (&["shadows", "renderer", "skybox"], headless_scene()),
        (&["shadows", "renderer", "grid"], headless_scene()),
        (&["shadows", "renderer", "gizmo"], headless_scene()),
        (
            &["shadows", "renderer", "grid", "wireframe", "gizmo"],
            headless_scene(),
        ),
        (
            &["ui"],
            holding(|runtime| {
                runtime.resources.insert(Arc::new(UiImageAtlas::new()));
                runtime.resources.insert(Arc::new(GlyphAtlas::default()));
                runtime.resources.insert(AssetStore::new());
            }),
        ),
    ];

    for (families, runtime) in boots {
        for absent in [
            TypeId::of::<Arc<dyn GraphicsDevice>>(),
            TypeId::of::<Arc<dyn PipelineSystem>>(),
            TypeId::of::<FrameContext>(),
            TypeId::of::<Arc<FrameContext>>(),
        ] {
            assert!(!runtime.holds(absent), "{families:?}: the premise");
        }
        let registrations: Vec<_> = families.iter().map(|id| registration_of(id)).collect();
        for caps in [DeviceCaps::default(), EVERY_CAP] {
            assert_eq!(
                check_registrations(&registrations, &runtime, &caps),
                Ok(()),
                "{families:?}: the check accepts them"
            );
            let agents = lane_agents(&registrations, &runtime, &caps)
                .unwrap_or_else(|refusal| panic!("{families:?} boot: {refusal}"));
            let ids: Vec<_> = agents.iter().map(|agent| agent.id()).collect();
            let expected: Vec<_> = registrations.iter().map(|r| r.agent).collect();
            assert_eq!(ids, expected, "{families:?}: one agent each");
        }
    }
}

/// **Boot refuses a family whose lanes read what the runtime does not
/// hold**, naming the family and the missing entry: its lane could never run.
#[test]
fn boot_refuses_a_family_without_what_its_lanes_read() {
    let images = |runtime: &mut Runtime| runtime.resources.insert(Arc::new(UiImageAtlas::new()));
    let glyphs = |runtime: &mut Runtime| runtime.resources.insert(Arc::new(GlyphAtlas::default()));
    let assets = |runtime: &mut Runtime| runtime.resources.insert(AssetStore::new());
    let refused: [(&[&str], Runtime, &str); 10] = [
        (&["audio"], Runtime::new(), "AudioMixBus"),
        (
            &["physics"],
            holding(|runtime| runtime.resources.insert(PhysicsSettings::default())),
            "PhysicsProvider",
        ),
        (&["script"], Runtime::new(), "ScriptRuntime"),
        (&["shadows"], Runtime::new(), "AssetStore"),
        (&["shadows", "renderer"], holding(assets), "IblBaker"),
        (&["skybox"], Runtime::new(), "IblBaker"),
        (&["wireframe"], Runtime::new(), "AssetStore"),
        (
            &["ui"],
            holding(|runtime| {
                glyphs(runtime);
                assets(runtime);
            }),
            "UiImageAtlas",
        ),
        (
            &["ui"],
            holding(|runtime| {
                images(runtime);
                assets(runtime);
            }),
            "GlyphAtlas",
        ),
        (
            &["ui"],
            holding(|runtime| {
                images(runtime);
                glyphs(runtime);
            }),
            "AssetStore",
        ),
    ];

    for (families, runtime, missing) in refused {
        let registrations: Vec<_> = families.iter().map(|id| registration_of(id)).collect();
        let last = registrations.last().expect("a family").family_name;
        for caps in [DeviceCaps::default(), EVERY_CAP] {
            match check_registrations(&registrations, &runtime, &caps) {
                Err(BootError::UnknownResource {
                    family, resource, ..
                }) => {
                    assert_eq!(family, last, "the family refused for want of {missing}");
                    assert!(
                        resource.contains(missing),
                        "{last}: the missing entry is the {missing}: {resource}"
                    );
                }
                other => panic!("{last}: expected the {missing} to be missing, got {other:?}"),
            }
        }
    }
}

/// **Boot refuses the sky and an overlay without the renderer**, naming the
/// family and the renderer: each runs after the renderer's run, which would
/// never come, so it would be skipped on every frame.
#[test]
fn boot_refuses_what_draws_over_the_scene_without_the_renderer() {
    for id in ["skybox", "grid", "wireframe", "gizmo"] {
        let registration = registration_of(id);
        assert_eq!(
            check_registrations(&[registration], &headless_scene(), &DeviceCaps::default()),
            Err(BootError::AfterUnknownFamily {
                family: registration.family_name,
                target: AgentId::new("renderer"),
            })
        );
    }
}

// ─── A frame with nowhere to draw ───────────────────────────────────────────

/// **Without a frame context nothing is drawn, and each agent names the
/// target.** Between two frames there is no `FrameContext`, so no target to
/// lend: each lane's `target` input is refused, even with every overlay
/// switched on, no encoder is opened, the deck holds no pass, and the
/// report's message says which input was missing.
#[test]
fn a_frame_without_a_frame_context_commits_no_pass_and_names_the_target() {
    let mut bus = LaneBus::new();
    bus.set_frame(FrameId(1));
    bus.publish(RenderWorld::new());
    bus.publish(GridView(GridConfig { enabled: true }));
    bus.publish(WireframeView(WireframeConfig {
        enabled: true,
        ..WireframeConfig::default()
    }));
    bus.publish(GizmoView(GizmoFrame::default()));
    bus.publish(UiScene::new());

    for id in ["renderer", "skybox", "grid", "wireframe", "gizmo", "ui"] {
        let device = Arc::new(FakeGpu::new());
        let runtime = Arc::new(drawing_runtime(&device));
        let mut agent = agent_on(id, &EVERY_CAP);
        let mut deck = OutputDeck::new();

        run_once(&mut agent, &runtime, &bus, &mut deck);

        assert!(deck.is_empty(), "{id}: no pass without a target");
        assert!(device.opened().is_empty(), "{id}: no encoder opened");
        let message = said(&agent);
        assert!(
            message.contains("target"),
            "{id}: the report's message names the missing target: {message:?}"
        );
    }
}
