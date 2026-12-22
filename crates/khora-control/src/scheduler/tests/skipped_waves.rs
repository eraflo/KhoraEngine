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

//! What a wave no agent of which runs leaves in the deck: everything the
//! earlier phases put there.

use super::{hosted, Family};
use crate::agent_registry::AgentRegistry;
use crate::scheduler::*;
use khora_core::agent::dependency::{AgentDependency, DependencyKind};
use khora_core::agent::gorna::AgentId;
use khora_core::agent::Terms;
use khora_core::agent::{Contention, ExecutionPhase, ExecutionTiming};
use khora_core::{EngineContext, Runtime};
use khora_data::ecs::World;
use std::any::TypeId;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The slot `TRANSFORM` writes, and one of the skipped agents declares.
#[derive(Default)]
struct Carried(u32);

/// The other skipped agent's slot.
#[derive(Default)]
struct Other(u32);

/// An agent of `phase` declaring `writes` and writing it, hard-depending on
/// `depends_on` when set.
struct Writer {
    id: AgentId,
    phase: ExecutionPhase,
    writes: TypeId,
    depends_on: Option<AgentId>,
    runs: Arc<AtomicUsize>,
}

impl Family for Writer {
    fn id(&self) -> AgentId {
        self.id
    }
    fn run(&mut self, _terms: &Terms, ctx: &mut EngineContext<'_>) {
        self.runs.fetch_add(1, Ordering::SeqCst);
        if self.writes == TypeId::of::<Carried>() {
            ctx.deck.slot::<Carried>().0 += 1;
        } else {
            ctx.deck.slot::<Other>().0 += 1;
        }
    }
    fn timing(&self) -> ExecutionTiming {
        let dependencies = (self.depends_on.iter())
            .map(|target| AgentDependency {
                target: *target,
                kind: DependencyKind::Hard,
            })
            .collect();
        ExecutionTiming {
            phase: self.phase,
            dependencies,
            ..ExecutionTiming::default()
        }
    }
    fn contention(&self) -> Contention {
        Contention::none().writing_deck([self.writes])
    }
}

/// **A wave skipped whole leaves the deck as the earlier phases left it.**
///
/// `TRANSFORM` writes [`Carried`]; the two agents of `OUTPUT`, one declaring
/// `Carried`, the other its own slot, hard-depend on an agent that never runs.
/// Both are skipped, serially and as one concurrent wave, and `Carried` reaches
/// the end of the frame as `TRANSFORM` wrote it.
#[test]
fn a_wave_skipped_whole_keeps_the_earlier_phases_slots() {
    for parallel in [false, true] {
        let ran = Arc::new(AtomicUsize::new(0));
        let skipped = Arc::new(AtomicUsize::new(0));
        let dependent = |name, writes| Writer {
            id: AgentId::new(name),
            phase: ExecutionPhase::OUTPUT,
            writes,
            depends_on: Some(AgentId::new("absent")),
            runs: Arc::clone(&skipped),
        };
        let agents = [
            Writer {
                id: AgentId::new("physics"),
                phase: ExecutionPhase::TRANSFORM,
                writes: TypeId::of::<Carried>(),
                depends_on: None,
                runs: Arc::clone(&ran),
            },
            dependent("grid", TypeId::of::<Carried>()),
            dependent("gizmo", TypeId::of::<Other>()),
        ];
        let mut registry = AgentRegistry::new();
        for agent in agents {
            registry.register(hosted(agent), 1.0);
        }
        let mut scheduler = ExecutionScheduler::from_registry(Arc::new(Mutex::new(registry)));
        scheduler.set_parallel_execution(parallel);

        scheduler.run_frame(&mut World::new(), Arc::new(Runtime::new()));

        assert_eq!(ran.load(Ordering::SeqCst), 1, "parallel {parallel}");
        assert_eq!(
            skipped.load(Ordering::SeqCst),
            0,
            "parallel {parallel}: an agent ran without its hard dependency"
        );
        assert_eq!(
            scheduler
                .deck_mut()
                .get::<Carried>()
                .map(|carried| carried.0),
            Some(1),
            "parallel {parallel}: the skipped wave lost what TRANSFORM wrote"
        );
    }
}
