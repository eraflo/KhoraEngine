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

//! What the per-agent cost models forecast of the frame, and the complexity
//! class each gives.

use super::*;
use crate::cost_model::ComplexityClass;
use crate::dcc_service::forecast::CostForecast;

const RENDERER: AgentId = AgentId::new("renderer");
const PHYSICS: AgentId = AgentId::new("physics");
const OVEN: AgentId = AgentId::new("oven");

/// Reports `agent`'s runs at `workloads`, in order, each taking `each_ms` per item.
fn feed(forecast: &mut CostForecast, agent: AgentId, each_ms: f64, workloads: &[f64]) {
    for n in workloads {
        forecast.observe(agent, *n, each_ms * n);
    }
}

/// An agent of one 1 ms row that runs off the frame.
struct Oven {
    place: Arc<Mutex<Place>>,
}

impl Agent for Oven {
    fn id(&self) -> AgentId {
        OVEN
    }
    fn offer(&mut self, request: &OfferRequest) -> Offer {
        let row = OfferRow {
            id: StrategyId::LowPower,
            cost: Cost {
                time: PerDevice {
                    cpu: Duration::from_millis(1),
                    ..PerDevice::default()
                },
                ..Cost::default()
            },
            quality: 0.5,
            confidence: CostBasis::Quoted,
        };
        Offer {
            agent: OVEN,
            epoch: request.epoch,
            rows: vec![row],
            floor: StrategyId::LowPower,
            current: StrategyId::LowPower,
            health: 1.0,
        }
    }
    fn apply(
        &mut self,
        _epoch: Epoch,
        _envelope: Option<&Envelope>,
        _pin: Option<StrategyId>,
        _allowed: Option<&[StrategyId]>,
    ) {
    }
    fn report(&self) -> Report {
        run_report("oven", Epoch::default(), 1_000, 1_000.0)
    }
    fn place(&self) -> Arc<Mutex<Place>> {
        Arc::clone(&self.place)
    }
    fn execution_timing(&self) -> khora_core::agent::ExecutionTiming {
        khora_core::agent::ExecutionTiming {
            phase: khora_core::agent::ExecutionPhase::BACKGROUND,
            ..Default::default()
        }
    }
}

/// Whether `record`'s round was shared under a forecast breach.
fn forecast_over(record: &EpochRecord) -> bool {
    (record.reasons.iter()).any(|reason| reason.contains("forecast"))
}

/// **The forecast sums the agents' models on the critical path**: serial, a
/// frame costs every model at its workload; in one wave, the slowest.
#[test]
fn the_forecast_sums_agent_models_on_the_critical_path() {
    // No models yet → nothing to anticipate.
    let mut forecast = CostForecast::default();
    assert!(forecast.frame_ms(&[], &[]).is_none());

    // Renderer: linear 3·n; Physics: linear 2·n; both at n = 100.
    feed(&mut forecast, RENDERER, 3.0, &[10.0, 20.0, 40.0, 100.0]);
    feed(&mut forecast, PHYSICS, 2.0, &[10.0, 20.0, 40.0, 100.0]);

    // Serial (empty plan): 300 + 200 = 500ms (within fit tolerance).
    let total = forecast.frame_ms(&[], &[]).expect("a fit is available");
    assert!((total - 500.0).abs() < 1.0, "serial forecast = {total}");

    // Concurrent wave [Renderer, Physics]: critical path = max(300, 200).
    let plan = vec![vec![RENDERER, PHYSICS]];
    let concurrent = forecast.frame_ms(&plan, &[]).expect("a fit is available");
    assert!(
        (concurrent - 300.0).abs() < 1.0,
        "concurrent forecast = {concurrent}"
    );
}

/// **The forecast leaves an agent at the background off the frame.**
///
/// The renderer costs 3·n and the oven 2·n, both at n = 100: the oven runs off
/// the frame, so the frame is forecast at the renderer's 300 ms, serial or with
/// the oven in the wave plan.
#[test]
fn the_forecast_leaves_an_agent_at_the_background_off_the_frame() {
    let mut forecast = CostForecast::default();
    feed(&mut forecast, RENDERER, 3.0, &[10.0, 20.0, 40.0, 100.0]);
    feed(&mut forecast, OVEN, 2.0, &[10.0, 20.0, 40.0, 100.0]);
    let background = [OVEN];

    let serial = (forecast.frame_ms(&[], &background)).expect("a fit is available");
    assert!((serial - 300.0).abs() < 1.0, "serial forecast = {serial}");

    let planned = vec![vec![RENDERER], vec![OVEN]];
    let with_a_plan = (forecast.frame_ms(&planned, &background)).expect("a fit is available");
    assert!(
        (with_a_plan - 300.0).abs() < 1.0,
        "forecast with a plan = {with_a_plan}"
    );
}

/// **Each agent is forecast at its own workload.**
///
/// The renderer last drew 100 items (3·n = 300 ms), physics last stepped 10
/// bodies (2·n = 20 ms): 320 ms. One workload shared by every agent would
/// forecast both at whichever agent reported last — 500 ms or 50 ms.
#[test]
fn each_agent_is_forecast_at_its_own_workload() {
    let mut forecast = CostForecast::default();
    feed(&mut forecast, RENDERER, 3.0, &[10.0, 20.0, 40.0, 100.0]);
    feed(&mut forecast, PHYSICS, 2.0, &[20.0, 40.0, 10.0]);

    let total = forecast.frame_ms(&[], &[]).expect("a fit is available");
    assert!((total - 320.0).abs() < 1.0, "forecast = {total}");
}

/// **An agent is forecast at its latest workload**, not its largest nor its
/// first: the renderer, at 3·n, is forecast at each workload it reports in turn.
#[test]
fn an_agent_is_forecast_at_its_latest_workload() {
    let mut forecast = CostForecast::default();
    feed(&mut forecast, RENDERER, 3.0, &[10.0, 100.0]);
    let heavy = forecast.frame_ms(&[], &[]).expect("a fit is available");
    assert!((heavy - 300.0).abs() < 1.0, "at 100 items = {heavy}");

    feed(&mut forecast, RENDERER, 3.0, &[20.0]);
    let light = forecast.frame_ms(&[], &[]).expect("a fit is available");
    assert!((light - 60.0).abs() < 1.0, "at 20 items = {light}");
}

/// **A single workload gives no class and no forecast.**
///
/// Runs of one size cannot tell a constant cost from a growing one. Physics,
/// seen at one size only, adds nothing to the frame the renderer is forecast,
/// alone or in the renderer's wave, and has no class beside the renderer's.
#[test]
fn a_single_workload_gives_no_class_and_no_forecast() {
    let mut forecast = CostForecast::default();
    feed(&mut forecast, PHYSICS, 2.0, &[100.0, 100.0, 100.0]);
    assert_eq!(forecast.classes().count(), 0);
    assert_eq!(forecast.frame_ms(&[], &[]), None);
    assert_eq!(forecast.frame_ms(&[vec![PHYSICS]], &[]), None);

    feed(&mut forecast, RENDERER, 3.0, &[10.0, 20.0, 40.0]);
    let classes: Vec<_> = forecast.classes().collect();
    assert_eq!(classes, vec![(RENDERER, ComplexityClass::Linear)]);
    for waves in [vec![], vec![vec![RENDERER, PHYSICS]]] {
        let total = forecast.frame_ms(&waves, &[]).expect("a fit is available");
        assert!((total - 120.0).abs() < 1.0, "{waves:?}: {total}");
    }
}

/// **The running DCC forecasts the frame by the waves published, less the
/// background.**
///
/// The renderer, physics and the oven each take 12 ms. The oven runs off the
/// frame and the other two in one wave: 12 ms fit the 16.7 ms frame, and no
/// round is tightened. Run serially, the two take 24 ms, and one is.
#[test]
fn the_running_dcc_forecasts_by_the_waves_less_the_background() {
    let (mut dcc, rx) = recording(DccConfig {
        min_epoch_ticks: 1,
        refresh_every_ticks: 1,
        ..DccConfig::default()
    });
    let (renderer, _renderer_ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    let (physics, _physics_ear) = Speaker::with_ear("physics", Duration::from_millis(2));
    dcc.register_agent(renderer, 1.0);
    dcc.register_agent(physics, 1.0);
    let place = Arc::new(Mutex::new(Place::new(OVEN)));
    dcc.register_agent(Arc::new(Mutex::new(Oven { place })), 1.0);
    let tx = dcc.event_sender();
    dcc.start(rx);
    assert!(wait_for(3, || !records(&dcc).is_empty()), "the first round");

    let waves = vec![vec![RENDERER, PHYSICS]];
    let one_wave = waves.clone();
    tx.send(TelemetryEvent::WavePlan { waves })
        .expect("the DCC listens");
    for us in [6_000_u32, 12_000] {
        for agent in ["renderer", "physics", "oven"] {
            let run = run_report(agent, Epoch::default(), u64::from(us), f64::from(us));
            tx.send(TelemetryEvent::AgentReport(run))
                .expect("the DCC listens");
        }
    }
    let in_one_wave = |dcc: &DccService| {
        (records(dcc).into_iter())
            .filter(|record| record.waves == one_wave && record.reports.len() == 3)
            .collect::<Vec<_>>()
    };
    // Several rounds, for the last reports to be read before one of them.
    let settled = wait_for(3, || in_one_wave(&dcc).len() >= 10);
    let side_by_side = in_one_wave(&dcc);
    tx.send(TelemetryEvent::WavePlan { waves: Vec::new() })
        .expect("the DCC listens");
    let serial = wait_for(3, || records(&dcc).iter().any(forecast_over));
    dcc.stop();

    assert!(settled, "{} rounds in one wave", side_by_side.len());
    let tightened = side_by_side.iter().find(|record| forecast_over(record));
    assert!(tightened.is_none(), "{:?}", tightened.map(|r| &r.reasons));
    assert!(serial, "24 ms are forecast over the frame");
}
