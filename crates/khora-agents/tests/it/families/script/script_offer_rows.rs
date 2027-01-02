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

//! With free frame time, GORNA lends the script family its whole level, and its agent runs it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use khora_control::gorna::{decide, Bid, Round};
use khora_core::agent::gorna::protocol::{
    CostBasis, Epoch, Offer, OfferRequest, OfferRow, Trigger,
};
use khora_core::agent::gorna::{AdaptationMode, AgentHints, AgentId, Planning, StrategyId};
use khora_core::agent::{Agent, AgentImportance};
use khora_core::ecs::entity::EntityId;
use khora_core::lane::cost::{Cost, PerDevice, PerLink};
use khora_core::lane::OutputDeck;
use khora_core::sync::LockExt;
use khora_data::flow::{ScriptInstance, ScriptProgram, ScriptView};
use khora_lanes::script::ScriptRuntime;

use super::project::{compile, Project};
use crate::families::script::fixtures::{bus_with, runtime_with};
use crate::families::{agent_of, run_once};
use crate::protocol::pin_with;

/// The frame offered for: 1/60 s.
const TARGET: Duration = Duration::from_micros(16_667);

/// `Plain`, not critical: each turn a loop.
const CREW: Project = &[(
    "game/crew.erg",
    "behavior Plain { int n = 0; void Update(float dt) { int i = 0; while (i < 300) { i += 1; } n += 1; } }",
)];

/// Returns the view of a frame where four `Plain`s are due.
fn four_plains() -> ScriptView {
    let instance = |index| ScriptInstance {
        entity: EntityId {
            index,
            generation: 0,
        },
        program: 0,
        arrival: None,
        translation: Default::default(),
        rotation: Default::default(),
        scale: Default::default(),
        row: Vec::new(),
    };
    ScriptView {
        left_scope: Vec::new(),
        fixed_steps: 0,
        fixed_delta_seconds: 0.0,
        resumed: false,
        starts_over: false,
        delta_seconds: TARGET.as_secs_f32(),
        input: Default::default(),
        components: Default::default(),
        programs: vec![ScriptProgram {
            module: CREW[0].0.to_owned(),
            behavior: "Plain".to_owned(),
        }],
        instances: (1..=4).map(instance).collect(),
    }
}

fn request() -> OfferRequest {
    OfferRequest {
        epoch: Epoch(1),
        target: TARGET,
        reply_by: Instant::now() + Duration::from_secs(1),
    }
}

/// The row `id` of `offer`.
fn row(offer: &Offer, id: StrategyId) -> OfferRow {
    *offer
        .rows
        .iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("a {id:?} row in {offer:?}"))
}

/// A bid as GORNA weighs one, under no policy, holding nothing.
fn bid(offer: Offer, importance: AgentImportance) -> Bid {
    Bid {
        offer,
        importance,
        mode: AdaptationMode::Learning,
        hints: AgentHints::default(),
        kept: None,
        late: false,
    }
}

/// A row of `micros` on the host and no memory.
fn on_cpu(id: StrategyId, micros: u64, quality: f32) -> OfferRow {
    OfferRow {
        id,
        cost: Cost {
            time: PerDevice {
                cpu: Duration::from_micros(micros),
                ..PerDevice::default()
            },
            ..Cost::default()
        },
        quality,
        confidence: CostBasis::Measured,
    }
}

/// **With free frame time, GORNA lends the script family its whole level.**
/// Four `Plain`s, none critical, so the critical level serves no turn on
/// time. The family's agent runs a frame on its critical level, so both
/// levels are priced — that one measured, the whole one quoted — and bids
/// beside a renderer whose dearer row takes half the frame. The round
/// upgrades the script to its whole level, the envelope it lends covers that
/// level, and the agent runs it from the next frame.
#[test]
fn with_free_frame_time_gorna_lends_the_script_family_its_whole_level() {
    let view = four_plains();
    let mut scripts = ScriptRuntime::new();
    let (module, _) = CREW[0];
    scripts.add_program(module, compile(CREW, module));
    let shared = Arc::new(Mutex::new(scripts));
    let runtime = Arc::new(runtime_with(&shared));
    let mut agent = agent_of("script");
    pin_with(&mut agent, StrategyId::LowPower, TARGET);
    run_once(
        &mut agent,
        &runtime,
        &bus_with(view.clone()),
        &mut OutputDeck::new(),
    );

    let offer = agent.offer(&request());
    let floor = row(&offer, StrategyId::LowPower);
    let whole = row(&offer, StrategyId::Balanced);
    assert!(
        floor.cost.time.cpu < whole.cost.time.cpu,
        "set-up: the critical level {:?} is cheaper than the whole one {:?}",
        floor.cost.time.cpu,
        whole.cost.time.cpu
    );
    assert_eq!(
        (floor.confidence, whole.confidence),
        (CostBasis::Measured, CostBasis::Quoted),
        "the level that ran is measured, the other quoted"
    );
    let renderer = Offer {
        agent: AgentId::new("renderer"),
        epoch: Epoch(1),
        rows: vec![
            on_cpu(StrategyId::LowPower, 2_000, 0.4),
            on_cpu(StrategyId::Balanced, 8_000, 1.0),
        ],
        floor: StrategyId::LowPower,
        current: StrategyId::LowPower,
        health: 1.0,
    };
    let bids = [
        bid(offer, AgentImportance::Critical),
        bid(renderer, AgentImportance::Important),
    ];
    let allocation = decide(&Round {
        epoch: Epoch(1),
        trigger: Trigger::Refresh,
        target: TARGET,
        memory: PerDevice::default(),
        link_rate: PerLink::default(),
        waves: &[],
        background: &[],
        bids: &bids,
        planning: Planning::default(),
    });
    let envelope = allocation
        .envelopes
        .iter()
        .find(|(id, _)| *id == agent.id())
        .map(|(_, envelope)| envelope.time.cpu)
        .expect("the script family's agent is lent an envelope");
    assert!(
        allocation.lend_to(&mut agent),
        "the allocation names the agent"
    );
    run_once(
        &mut agent,
        &runtime,
        &bus_with(view),
        &mut OutputDeck::new(),
    );

    assert!(
        envelope < TARGET,
        "the envelope is the upgraded row's, not the whole frame: {envelope:?}"
    );
    assert!(
        envelope >= whole.cost.time.cpu,
        "the envelope {envelope:?} covers the whole level {:?}",
        whole.cost.time.cpu
    );
    let installed = agent.place().lock_recovered().installed_row();
    assert_eq!(
        installed,
        Some(StrategyId::Balanced),
        "the agent runs its whole level"
    );
}
