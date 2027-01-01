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

//! What the shipped lanes and agents actually declare.
//!
//! The scheduler's own tests prove the *mechanism* on synthetic declarations.
//! They cannot catch the failure mode that matters here: an agent that declares
//! more than it touches breaks nothing, reddens nothing, and quietly serialises
//! a wave that could have run concurrently. Only the real declarations can show
//! that, so they are asserted here, whole: a read too many fails like a read
//! missing. The loading family's are in its own folder: its two lanes read
//! request channels and stage what they load.

use std::any::{type_name, TypeId};
use std::sync::{Arc, Mutex};

use crate::families::{agent_of, agent_on, registration_of, EVERY_CAP};
use khora_core::agent::{Agent, Contention, ExecutionPhase};
use khora_core::audio::AudioMixBus;
use khora_core::event::Channel;
use khora_core::lane::guard::{SinkKind, SourceKind};
use khora_core::lane::io::{Budget, FixedStep, Target};
use khora_core::lane::ClearColor;
use khora_core::physics::{ContactBatch, PhysicsProvider};
use khora_core::projection::Interest;
use khora_core::renderer::api::frame::FrameContext;
use khora_core::renderer::api::shadow::ShadowFrame;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::script::{BehaviorWriteback, CommandBuffer, ScriptEvent, ScriptReads};
use khora_data::flow::{
    AudioPlaybackWriteback, AudioView, PhysicsStepResult, ReservationView, ScriptView, ShadowView,
    StampCatalogView,
};
use khora_data::render::{
    GizmoPassSlot, GizmoView, GridPassSlot, GridView, RenderWorld, ScenePassSlot, ShadowPassSlot,
    SkyboxPassSlot, TransparentPassSlot, UiPassSlot, WireframePassSlot, WireframeView,
};
use khora_data::ui::{GlyphAtlas, UiImageAtlas, UiScene};
use khora_data::{AssetStore, IblBaker};
use khora_lanes::script::ScriptRuntime;
use khora_script::reload::ScriptReload;

/// A type, and its name for a message.
type Named = (TypeId, &'static str);

/// Returns `T` and its name.
fn named<T: ?Sized + 'static>() -> Named {
    (TypeId::of::<T>(), type_name::<T>())
}

/// The physics provider as the engine registers it.
type SharedProvider = Arc<Mutex<Box<dyn PhysicsProvider>>>;

// ─── What the lanes declare ─────────────────────────────────────────────────

/// Asserts `found` and `expected` hold the same entries, whatever their
/// order; `what` names whose they are.
fn assert_same<K: Copy + PartialEq + std::fmt::Debug>(
    found: &[(K, TypeId, &'static str)],
    expected: &[(K, Named)],
    what: &str,
) {
    for (kind, (ty, name)) in expected {
        let holds = (found.iter()).any(|(k, t, _)| k == kind && t == ty);
        assert!(holds, "{what}: {name} ({kind:?}) in {found:?}");
    }
    assert_eq!(found.len(), expected.len(), "{what}: no more: {found:?}");
}

/// **Each lane declares what it reads and writes, and nothing else.** A lane
/// that draws takes its pipelines from the pass, never as a runtime resource
/// a headless boot does not hold; a lit lane's read of the shadow frame is
/// what orders the renderer after the shadows. Only the physics provider and
/// the scripting world are locked: their lanes change them.
#[test]
fn each_lane_declares_what_it_reads_and_writes() {
    use SinkKind::{Deck as ToDeck, Pass};
    use SourceKind::{Budget as Lent, Bus, Deck, Frame, Locked, Resource};

    let scene = (Bus, named::<RenderWorld>());
    let target = (Frame, named::<Target>());
    let assets = (Resource, named::<AssetStore>());
    let environment = (Resource, named::<IblBaker>());
    let clear = (Frame, named::<ClearColor>());
    let shadows = (Deck, named::<ShadowFrame>());
    let lit = vec![scene, target, clear, shadows, assets, environment];
    let passes = vec![
        (Pass, named::<ScenePassSlot>()),
        (Pass, named::<TransparentPassSlot>()),
    ];

    let table = [
        (
            "audio",
            "SpatialMixingLane",
            vec![
                (Bus, named::<AudioView>()),
                (Resource, named::<Arc<dyn AudioMixBus>>()),
            ],
            vec![(ToDeck, named::<AudioPlaybackWriteback>())],
        ),
        (
            "physics",
            "StandardPhysicsLane",
            vec![
                (Locked, named::<SharedProvider>()),
                (Frame, named::<FixedStep>()),
            ],
            vec![
                (ToDeck, named::<PhysicsStepResult>()),
                (ToDeck, named::<ContactBatch>()),
            ],
        ),
        (
            "script",
            "BudgetedScriptLane",
            vec![
                (Bus, named::<ScriptView>()),
                (Bus, named::<ReservationView>()),
                (Bus, named::<StampCatalogView>()),
                (Locked, named::<Arc<Mutex<ScriptRuntime>>>()),
                (Lent, named::<Budget>()),
            ],
            vec![
                (ToDeck, named::<CommandBuffer>()),
                (ToDeck, named::<BehaviorWriteback>()),
            ],
        ),
        (
            "shadows",
            "ShadowsLane",
            vec![scene, (Bus, named::<ShadowView>()), assets],
            vec![
                (Pass, named::<ShadowPassSlot>()),
                (ToDeck, named::<ShadowFrame>()),
            ],
        ),
        (
            "renderer",
            "SimpleUnlitLane",
            vec![scene, target, clear, assets],
            passes.clone(),
        ),
        ("renderer", "LitForwardLane", lit.clone(), passes.clone()),
        ("renderer", "ForwardPlusLane", lit, passes),
        (
            "skybox",
            "SkyboxLane",
            vec![scene, target, environment],
            vec![(Pass, named::<SkyboxPassSlot>())],
        ),
        (
            "grid",
            "GridLane",
            vec![(Bus, named::<GridView>()), scene, target],
            vec![(Pass, named::<GridPassSlot>())],
        ),
        (
            "wireframe",
            "WireframeLane",
            vec![(Bus, named::<WireframeView>()), scene, target, assets],
            vec![(Pass, named::<WireframePassSlot>())],
        ),
        (
            "gizmo",
            "GizmoLane",
            vec![(Bus, named::<GizmoView>()), scene, target],
            vec![(Pass, named::<GizmoPassSlot>())],
        ),
        (
            "ui",
            "UiLane",
            vec![
                (Bus, named::<UiScene>()),
                target,
                (Resource, named::<Arc<UiImageAtlas>>()),
                (Resource, named::<Arc<GlyphAtlas>>()),
                assets,
            ],
            vec![(Pass, named::<UiPassSlot>())],
        ),
    ];

    for (family, name, reads, writes) in table {
        let lane = (registration_of(family).lanes.iter())
            .map(|make| make())
            .find(|lane| lane.name().ends_with(name))
            .unwrap_or_else(|| panic!("the {family} family has a `{name}`"));
        let declaration = lane.declaration();
        let inputs: Vec<_> = (declaration.inputs().iter())
            .map(|input| (input.kind, input.ty, input.type_name))
            .collect();
        assert_same(&inputs, &reads, &format!("{name} reads"));
        let outputs: Vec<_> = (declaration.outputs().iter())
            .map(|output| (output.kind, output.ty, output.type_name))
            .collect();
        assert_same(&outputs, &writes, &format!("{name} writes"));
    }
}

// ─── What the agents declare ────────────────────────────────────────────────

/// **Each agent contends for what its lanes read and write**, and for what
/// it lends them: the device and the pipeline system always, the frame context
/// when a target comes from it. Nothing is locked but the physics provider and
/// the scripting world; a read left out would be refused by
/// `EngineContext::resource`, and a slot left out would lose one writer's
/// value at the merge of a concurrent wave. The UI's atlases are filled by
/// data systems before any agent runs: a lock would keep every other reader
/// out of its wave for nothing.
#[test]
fn each_agent_contends_for_what_its_lanes_read_and_write() {
    let lent = [
        named::<Arc<dyn GraphicsDevice>>(),
        named::<Arc<dyn PipelineSystem>>(),
    ];
    let frame = named::<Arc<FrameContext>>();
    let assets = named::<AssetStore>();
    let environment = named::<IblBaker>();

    let table = [
        (
            "audio",
            vec![named::<Arc<dyn AudioMixBus>>()],
            vec![],
            vec![named::<AudioPlaybackWriteback>()],
        ),
        (
            "physics",
            vec![],
            vec![named::<SharedProvider>()],
            vec![named::<PhysicsStepResult>(), named::<ContactBatch>()],
        ),
        (
            "script",
            vec![],
            vec![named::<Arc<Mutex<ScriptRuntime>>>()],
            vec![named::<CommandBuffer>(), named::<BehaviorWriteback>()],
        ),
        (
            "shadows",
            vec![assets],
            vec![],
            vec![named::<ShadowFrame>(), named::<ShadowPassSlot>()],
        ),
        (
            "renderer",
            vec![frame, assets, environment],
            vec![],
            vec![named::<ScenePassSlot>(), named::<TransparentPassSlot>()],
        ),
        (
            "skybox",
            vec![frame, environment],
            vec![],
            vec![named::<SkyboxPassSlot>()],
        ),
        ("grid", vec![frame], vec![], vec![named::<GridPassSlot>()]),
        (
            "wireframe",
            vec![frame, assets],
            vec![],
            vec![named::<WireframePassSlot>()],
        ),
        ("gizmo", vec![frame], vec![], vec![named::<GizmoPassSlot>()]),
        (
            "ui",
            vec![
                frame,
                assets,
                named::<Arc<UiImageAtlas>>(),
                named::<Arc<GlyphAtlas>>(),
            ],
            vec![],
            vec![named::<UiPassSlot>()],
        ),
    ];

    for (id, reads, locks, slots) in table {
        let contention = agent_on(id, &EVERY_CAP).contention();
        for (found, expected, what) in [
            (&contention.reads, [&lent[..], &reads].concat(), "reads"),
            (&contention.writes, locks, "locks"),
            (&contention.deck, slots, "writes"),
        ] {
            for (ty, name) in &expected {
                assert!(found.contains(ty), "the `{id}` agent {what} {name}");
            }
            let names: Vec<_> = expected.iter().map(|(_, name)| name).collect();
            assert_eq!(found.len(), expected.len(), "`{id}` {what} only {names:?}");
        }
    }
}

/// **The script family's agent leaves the engine's channels and the demand to
/// the intake.** The `script_intake` data system drains the reload and event
/// channels and announces to the demand before the flow projects; the
/// family's lane only runs behaviors. Declaring a lock on a channel it never
/// drains would serialise every other user of that channel for nothing. It
/// still locks the scripting world its lane runs against.
#[test]
fn the_script_agent_locks_neither_engine_channel_nor_reaches_the_demand() {
    let contention = agent_of("script").contention();

    assert!(
        !contention.may_reach(TypeId::of::<Channel<ScriptReload>>()),
        "the reload channel is the intake's"
    );
    assert!(
        !contention.may_reach(TypeId::of::<Channel<ScriptEvent>>()),
        "the event channel is the intake's"
    );
    assert!(
        !contention.may_reach(TypeId::of::<Arc<Interest<ScriptReads>>>()),
        "the demand is announced to by the intake"
    );
    assert!(
        contention.may_lock(TypeId::of::<Arc<Mutex<ScriptRuntime>>>()),
        "the lane still runs against the scripting world"
    );
}

// ─── Side by side in a wave ─────────────────────────────────────────────────

/// One agent as the scheduler groups it: the phase it runs in and what it
/// declares.
struct Placed {
    phase: ExecutionPhase,
    contention: Contention,
}

/// Where `phase` runs in the frame's default phase order.
fn rank(phase: ExecutionPhase) -> usize {
    ExecutionPhase::DEFAULT_ORDER
        .iter()
        .position(|p| *p == phase)
        .unwrap_or_else(|| panic!("{phase:?} is a phase of the frame's order"))
}

/// What `one` and `other` would fight over in a wave, leaving out a deck slot
/// one reads and the other writes in an **earlier** phase. Waves are formed
/// within a phase, and the boot accepts a deck read only of a slot an earlier
/// phase wrote, so such a pair never shares a wave: the reader sees the slot
/// as that phase left it. Anything else — a resource locked by one and read
/// or locked by the other, a slot both write, a slot read and written within
/// one phase — is reported.
fn wave_conflicts(one: &Placed, other: &Placed) -> Vec<TypeId> {
    let read_after_written = |reader: &Placed, writer: &Placed, slot: &TypeId| {
        reader.contention.deck_reads.contains(slot)
            && writer.contention.deck.contains(slot)
            && rank(writer.phase) < rank(reader.phase)
    };
    one.contention
        .conflicts_with(&other.contention)
        .into_iter()
        .filter(|slot| {
            !read_after_written(one, other, slot) && !read_after_written(other, one, slot)
        })
        .collect()
}

/// **The gain the contract was written for**: no two of the seven agents that
/// draw would fight in a wave, and no slot is claimed twice. What they share
/// at run time they only read, and a shared *read* is not contention — if it
/// were, each would land in a wave of its own. A deck slot one of them reads
/// from another's earlier phase (the renderer reads the shadows' frame) keeps
/// the two in different phases, never in one wave, so it is not counted
/// ([`wave_conflicts`]).
#[test]
fn the_agents_that_draw_do_not_contend() {
    let all = [
        "renderer",
        "shadows",
        "skybox",
        "grid",
        "wireframe",
        "gizmo",
        "ui",
    ]
    .map(|id| {
        let agent = agent_on(id, &EVERY_CAP);
        let placed = Placed {
            phase: agent.execution_timing().phase,
            contention: agent.contention(),
        };
        (id, placed)
    });

    for (position, (name, one)) in all.iter().enumerate() {
        for (other_name, other) in &all[position + 1..] {
            let conflicts = wave_conflicts(one, other);
            assert!(
                conflicts.is_empty(),
                "the {name} and the {other_name} share handles by reading them: {conflicts:?}"
            );
            let claimed = &other.contention.deck;
            assert!(
                one.contention
                    .deck
                    .iter()
                    .all(|slot| !claimed.contains(slot)),
                "the {name} and the {other_name} claim one slot"
            );
        }
    }
}
