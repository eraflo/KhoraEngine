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

//! A frame that ran long still runs everything: what gives way on a late
//! machine is quality, decided by GORNA, never an agent's turn.

use super::{hosted, Family};
use crate::agent_registry::AgentRegistry;
use crate::scheduler::*;
use khora_core::agent::gorna::AgentId;
use khora_core::agent::Terms;
use khora_core::agent::{AgentImportance, ExecutionPhase, ExecutionTiming};
use khora_core::{EngineContext, Runtime};
use khora_data::ecs::World;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// An agent of `phase` that works for `works` and counts its runs.
struct Worker {
    id: AgentId,
    phase: ExecutionPhase,
    importance: AgentImportance,
    works: Duration,
    runs: Arc<AtomicUsize>,
}

impl Family for Worker {
    fn id(&self) -> AgentId {
        self.id
    }
    fn run(&mut self, _terms: &Terms, _ctx: &mut EngineContext<'_>) {
        self.runs.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.works);
    }
    fn timing(&self) -> ExecutionTiming {
        ExecutionTiming {
            phase: self.phase,
            importance: self.importance,
            ..ExecutionTiming::default()
        }
    }
}

/// **An optional family runs on a late frame.**
///
/// `TRANSFORM` works for 40 ms, longer than a frame at any usual rate; the two
/// optional agents of `OUTPUT` run after it all the same, serially and as one
/// concurrent wave.
#[test]
fn an_optional_family_runs_on_a_late_frame() {
    for parallel in [false, true] {
        let worked = Arc::new(AtomicUsize::new(0));
        let grid = Arc::new(AtomicUsize::new(0));
        let gizmo = Arc::new(AtomicUsize::new(0));
        let optional = |name, runs: &Arc<AtomicUsize>| Worker {
            id: AgentId::new(name),
            phase: ExecutionPhase::OUTPUT,
            importance: AgentImportance::Optional,
            works: Duration::ZERO,
            runs: Arc::clone(runs),
        };
        let agents = [
            Worker {
                id: AgentId::new("physics"),
                phase: ExecutionPhase::TRANSFORM,
                importance: AgentImportance::Critical,
                works: Duration::from_millis(40),
                runs: Arc::clone(&worked),
            },
            optional("grid", &grid),
            optional("gizmo", &gizmo),
        ];
        let mut registry = AgentRegistry::new();
        for agent in agents {
            registry.register(hosted(agent), 1.0);
        }
        let mut scheduler = ExecutionScheduler::from_registry(Arc::new(Mutex::new(registry)));
        scheduler.set_parallel_execution(parallel);

        scheduler.run_frame(&mut World::new(), Arc::new(Runtime::new()));

        let runs = [&worked, &grid, &gizmo].map(|runs| runs.load(Ordering::SeqCst));
        assert_eq!(runs, [1, 1, 1], "physics, grid, gizmo; parallel {parallel}");
    }
}
