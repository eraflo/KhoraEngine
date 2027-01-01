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

//! A guard's script playing in a world that is saved and loaded: what the
//! tests of a game saved against its scene share.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_agents::lane_agent::LaneAgent;
use khora_control::substrate::run_data_systems;
use khora_core::agent::gorna::StrategyId;
use khora_core::ecs::entity::EntityId;
use khora_core::event::Channel;
use khora_core::lane::{LaneBus, OutputDeck};
use khora_core::script::{engine_event_channel, ScriptEvent};
use khora_core::Runtime;
use khora_data::ecs::{TickPhase, World};
use khora_data::flow::{Flow, FlowContext, ScriptFlow};
use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
use khora_lanes::script::ScriptRuntime;
use khora_script::arena::Persisted;

use super::behavior_session::{compile, declared_in, Project};
use super::fixtures::{publish_script_views, runtime_with, SharedScripts};
use super::script_intake::run_intake;
use crate::families::{agent_of, run_once};
use crate::protocol::pin_with;

/// The module a guard's project declares its `Guard` in.
pub const MODULE: &str = "ai/guard.erg";

/// Registers the components of `project`'s guard — `Guard` and its state
/// companion `Guard#state` — in `world`, as the engine does once its scripts
/// compile.
pub fn declare(world: &mut World, project: Project) {
    let report = apply_declarations(
        world,
        &mut DeclaredComponents::default(),
        &[declared_in(MODULE, &compile(project, MODULE))],
    );
    assert!(report.refused.is_empty(), "{report:?}");
}

/// One running session: its world, the flow projecting it, the agent and the
/// scripting world it drives, and the engine's event queue.
pub struct GuardSession {
    pub world: World,
    pub events: Channel<ScriptEvent>,
    flow: ScriptFlow,
    /// Whether the flow ran before, as the substrate keeps it: its first run
    /// is a resumption.
    projected: bool,
    agent: LaneAgent,
    scripts: SharedScripts,
    runtime: Arc<Runtime>,
}

impl GuardSession {
    /// Starts a session over `world`, wired the way the engine wires one,
    /// with the module of `project` compiled and its components registered.
    pub fn over(mut world: World, project: Project) -> Self {
        declare(&mut world, project);
        let mut scripts = ScriptRuntime::new();
        scripts.add_program(MODULE, compile(project, MODULE));
        let scripts = Arc::new(Mutex::new(scripts));
        let events = engine_event_channel();
        let mut runtime = runtime_with(&scripts);
        runtime.resources.insert(events.clone());

        let mut agent = agent_of("script");
        // The DCC does this every frame; without it there is no fuel and
        // every behavior is deferred.
        pin_with(&mut agent, StrategyId::Balanced, Duration::from_millis(50));

        Self {
            world,
            events,
            flow: ScriptFlow::default(),
            projected: false,
            agent,
            scripts,
            runtime: Arc::new(runtime),
        }
    }

    /// Runs one frame of `delta` seconds: projects, runs the agent, then the
    /// frame-boundary systems that write back what it observed.
    pub fn frame(&mut self, delta: f32) {
        let ctx = FlowContext {
            resumed: !self.projected,
            scope: None,
        };
        self.projected = true;
        let selection = self.flow.select(&self.world, &self.runtime, ctx);
        let mut view = self.flow.project(&self.world, &selection, &self.runtime);
        view.delta_seconds = delta;

        let mut bus = LaneBus::new();
        publish_script_views(&mut bus, view);
        let mut deck = OutputDeck::new();
        // What the engine handed over is taken in first, as the boundary does.
        run_intake(&self.runtime);
        run_once(&mut self.agent, &self.runtime, &bus, &mut deck);
        let phase = TickPhase::Maintenance;
        run_data_systems(&mut self.world, &self.runtime, &mut deck, phase);
    }

    /// Returns a field of the guard, as the scripting world holds it.
    pub fn int_of(&self, guard: EntityId, field: &str) -> Option<i64> {
        let scripts = self.scripts.lock().expect("the scripting world");
        let slot = scripts
            .program(MODULE)
            .expect("loaded")
            .layout("Guard")
            .expect("declared")
            .slot_of(field)
            .expect("the field is declared");
        match scripts.peek(guard, "Guard")?.fields.get(slot)? {
            Persisted::Scalar(value) => value.as_int(),
            _ => None,
        }
    }
}
