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

//! A kept layer swapped back in watches its price as a fresh one would: what
//! it saw before it was swapped out says nothing about the envelope it runs
//! under now.

use std::sync::Arc;
use std::time::Duration;

use khora_agents::lane_agent::{lane_agent, LaneAgent};
use khora_core::agent::gorna::protocol::Epoch;
use khora_core::agent::gorna::StrategyId;
use khora_core::agent::registration::AgentRegistration;
use khora_core::agent::{Agent, AgentImportance, ExecutionPhase, Wake};
use khora_core::gpu::DeviceCaps;
use khora_core::lane::cost::Cost;
use khora_core::lane::level::Level;
use khora_core::lane::{Lane, LaneError, LaneReport, OutputDeck};
use khora_core::Runtime;

use super::fixtures::{
    host_envelope, level, run, runtime, wakes_of, Plan, ProbeOutputs, Recorded, LADDER,
};
use super::health::{Effort, EffortFamily, EffortInput};
use crate::protocol::pin;

/// Runs one frame of `agent` on a load of `load`; the ladder level it
/// recorded.
fn level_at(agent: &mut LaneAgent, number: u64, load: u32) -> Option<usize> {
    let mut deck = OutputDeck::new();
    run(agent, number, &runtime(load, Plan::default()), &mut deck);
    deck.get::<Recorded>().map(|recorded| recorded.level)
}

/// **A reinstated layer whose quote stops fitting wakes its agent.** The
/// ladder's middle level costs `2 × load` µs. Lent 205 µs on a load of 100,
/// it runs at 200 µs; on 104 it costs 208 µs, stops fitting, and the agent
/// moves to the first level — the middle layer is kept. Lent 210 µs, the
/// agent reinstates it. On a load of 109 it costs 218 µs: within the drift of
/// its 200 µs quote, beyond the 210 µs envelope. A fresh layer would raise
/// `QuoteUnfit` on that run; the reinstated one must too, whatever it saw
/// before it was kept — else it runs over its envelope until the quote ages.
#[test]
fn a_reinstated_layer_whose_quote_stops_fitting_wakes_its_agent() {
    let mut agent = lane_agent(&LADDER, &DeviceCaps::default());
    agent.apply(Epoch(1), Some(&host_envelope(205)), None, None);

    assert_eq!(level_at(&mut agent, 1, 100), Some(1), "200 µs fits 205 µs");
    assert_eq!(level_at(&mut agent, 2, 104), Some(1));
    assert!(wakes_of(&agent).contains(&Wake::QuoteUnfit));
    assert_eq!(
        level_at(&mut agent, 3, 104),
        Some(1),
        "woken, the first level staged"
    );
    assert_eq!(
        level_at(&mut agent, 4, 104),
        Some(0),
        "the first level runs"
    );
    assert!(wakes_of(&agent).is_empty(), "{:?}", wakes_of(&agent));

    agent.apply(Epoch(2), Some(&host_envelope(210)), None, None);
    assert_eq!(
        level_at(&mut agent, 5, 104),
        Some(0),
        "woken, the middle level reinstated"
    );
    assert_eq!(
        level_at(&mut agent, 6, 109),
        Some(1),
        "the kept middle layer runs"
    );

    assert!(
        wakes_of(&agent).contains(&Wake::QuoteUnfit),
        "the reinstated layer ran at 218 µs under a 210 µs envelope and woke nothing: {:?}",
        wakes_of(&agent)
    );
}

/// **A reinstated layer refused an input wakes its agent.** The ladder's
/// middle level runs; a frame without its plan refuses it (`Missing`), the
/// agent drops the ladder's prices and stages the first level, and the middle
/// layer is kept — refused. The plan back, the first level runs and prices
/// the ladder again; lent 205 µs, the agent reinstates the middle layer. A
/// frame without the plan refuses it again: a fresh layer would raise
/// `InputRefused(Missing)` — the agent must hear of it, and drop the price it
/// chose the row on — whatever the layer was refused before it was kept.
#[test]
fn a_reinstated_layer_refused_an_input_wakes_its_agent() {
    use khora_core::agent::gorna::protocol::OfferRequest;
    use khora_core::lane::guard::Reason;
    use std::sync::Arc;

    let without_a_plan = || {
        let mut runtime = khora_core::Runtime::new();
        runtime.resources.insert(super::fixtures::Load(100));
        Arc::new(runtime)
    };
    let with_a_plan = || runtime(100, Plan::default());
    let mut deck = OutputDeck::new();
    let mut agent = lane_agent(&LADDER, &DeviceCaps::default());
    agent.apply(Epoch(1), Some(&host_envelope(205)), None, None);

    run(&mut agent, 1, &with_a_plan(), &mut deck);
    run(&mut agent, 2, &without_a_plan(), &mut deck);
    assert!(wakes_of(&agent).contains(&Wake::InputRefused(Reason::Missing)));
    run(&mut agent, 3, &without_a_plan(), &mut deck);
    let first = run(&mut agent, 4, &with_a_plan(), &mut deck).expect("a layer ran");
    assert_eq!(first.row, khora_core::agent::gorna::StrategyId::LowPower);

    let request: OfferRequest = super::fixtures::offer_request(2);
    let _ = agent.offer(&request);
    agent.apply(Epoch(2), Some(&host_envelope(205)), None, None);
    run(&mut agent, 5, &with_a_plan(), &mut deck);
    let _ = run(&mut agent, 6, &without_a_plan(), &mut deck);
    assert_eq!(
        super::fixtures::installed_row(&agent),
        Some(khora_core::agent::gorna::StrategyId::Balanced),
        "the kept middle layer was reinstated"
    );

    assert!(
        wakes_of(&agent).contains(&Wake::InputRefused(Reason::Missing)),
        "the reinstated layer was refused its plan and woke nothing: {:?}",
        wakes_of(&agent)
    );
}

/// **A reinstated layer drifts from its row's last full quote**, not from the
/// quote it ran on before.
///
/// The middle level is quoted 200 µs on a load of 100, then 218 µs on 109, when
/// every row is quoted again and the first level is chosen instead. Reinstated
/// on a load of 115, it costs 230 µs: within the drift of 218, beyond that of
/// 200. Waking the agent there would quote every lane for nothing.
#[test]
fn a_reinstated_layer_drifts_from_its_rows_last_full_quote() {
    let mut agent = lane_agent(&LADDER, &DeviceCaps::default());
    agent.apply(Epoch(1), Some(&host_envelope(205)), None, None);
    assert_eq!(level_at(&mut agent, 1, 100), Some(1), "200 µs fits 205 µs");
    assert_eq!(level_at(&mut agent, 2, 50), Some(1));
    assert_eq!(wakes_of(&agent), [Wake::QuoteDrift], "100 µs from 200");
    assert_eq!(
        level_at(&mut agent, 3, 109),
        Some(1),
        "every row quoted, the first level staged"
    );
    assert!(!wakes_of(&agent).contains(&Wake::QuoteDrift));
    assert_eq!(level_at(&mut agent, 4, 109), Some(0));

    agent.apply(Epoch(2), Some(&host_envelope(250)), None, None);
    assert_eq!(level_at(&mut agent, 5, 109), Some(0));
    assert_eq!(
        level_at(&mut agent, 6, 115),
        Some(1),
        "the kept middle layer runs"
    );

    assert_eq!(wakes_of(&agent), [], "230 µs is within the drift of 218");
}

const WORN_LEVELS: &[Level] = &[
    level(StrategyId::LowPower, "spare"),
    level(StrategyId::Balanced, "worn"),
];

/// Two levels, each reporting what the frame's [`Effort`] says.
#[derive(Default)]
struct WornLane;

impl Lane for WornLane {
    type Family = EffortFamily;
    type Inputs<'f> = EffortInput<'f>;

    fn levels(&self) -> &[Level] {
        WORN_LEVELS
    }

    fn cost(&self, _level: usize, _inputs: &EffortInput<'_>) -> Cost {
        Cost::default()
    }

    fn record(
        &mut self,
        _level: usize,
        inputs: &mut EffortInput<'_>,
        _out: &mut ProbeOutputs,
    ) -> Result<LaneReport, LaneError> {
        Ok(LaneReport {
            done: inputs.effort.done,
            stalled: inputs.effort.stalls,
            message: None,
        })
    }
}

static WORN: AgentRegistration = khora_core::register_agent! {
    family: EffortFamily,
    phase: ExecutionPhase::TRANSFORM,
    importance: AgentImportance::Important,
    after: [],
    fixed_step: None,
    lanes: [WornLane],
};

/// **A layer swapped back in starts over**: what it did before it was kept is
/// not reported again.
///
/// Its last run before did a quarter of its work and stalled. Its first run back
/// is refused its input, which says nothing of either, so the report is that of
/// a layer just prepared: all done, no stall.
#[test]
fn a_layer_swapped_back_in_starts_over() {
    let mut runtime = Runtime::new();
    runtime.resources.insert(Effort {
        done: 0.25,
        takes: Duration::ZERO,
        fails: false,
        stalls: true,
    });
    let stalling = Arc::new(runtime);
    let without_an_effort = Arc::new(Runtime::new());
    let mut deck = OutputDeck::new();
    let mut agent = lane_agent(&WORN, &DeviceCaps::default());

    pin(&mut agent, StrategyId::Balanced);
    let worn = run(&mut agent, 1, &stalling, &mut deck).expect("a layer ran");
    assert_eq!(
        (worn.row, worn.done, worn.stalled),
        (StrategyId::Balanced, 0.25, true)
    );
    pin(&mut agent, StrategyId::LowPower);
    run(&mut agent, 2, &stalling, &mut deck);
    let spare = run(&mut agent, 3, &stalling, &mut deck).expect("a layer ran");
    assert_eq!(spare.row, StrategyId::LowPower);
    pin(&mut agent, StrategyId::Balanced);
    run(&mut agent, 4, &stalling, &mut deck);

    let back = run(&mut agent, 5, &without_an_effort, &mut deck).expect("a layer ran");

    assert_eq!(back.row, StrategyId::Balanced);
    assert_eq!(back.switch, Some(Duration::ZERO), "reinstated, not rebuilt");
    assert!(
        back.message.is_some_and(|said| said.contains("refused")),
        "the run was refused"
    );
    assert_eq!(back.done, 1.0, "the share done before it was kept");
    assert!(!back.stalled, "the stall from before it was kept");
}
