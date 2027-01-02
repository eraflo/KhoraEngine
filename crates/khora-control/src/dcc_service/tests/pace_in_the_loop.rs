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

//! The machine's pace in the running DCC's loop: the frames answer the rows
//! each round plans, and the setpoint answers the frames.

use super::*;

/// The frame time shown to the DCC every 10 ms, in milliseconds.
const SHOWN_MS: f64 = 100.0;

/// A period of a display of `hz`, in milliseconds.
fn period_ms(hz: f32) -> f64 {
    1_000.0 / f64::from(hz)
}

/// The periods of a display of `hz` the DCC aims for.
fn periods(dcc: &DccService, hz: f32) -> u32 {
    (dcc.get_context().setpoint.as_secs_f64() * 1_000.0 / period_ms(hz)).round() as u32
}

/// Whether the last round planned `agent`'s upgrade.
fn upgraded(dcc: &DccService, agent: &'static str) -> bool {
    records(dcc).last().is_some_and(|record| {
        (record.decision.planned.iter())
            .any(|(id, row)| *id == AgentId::new(agent) && *row == StrategyId::Balanced)
    })
}

/// Shows the DCC `seconds` of frame time, each frame's host and GPU time in
/// milliseconds given by `frame`; the periods aimed for, each time they change.
fn run(
    dcc: &DccService,
    hz: f32,
    seconds: f64,
    frame: impl Fn(&DccService) -> (f64, f64),
) -> Vec<u32> {
    run_timed(dcc, hz, seconds, |dcc, _| {
        let (cpu, gpu) = frame(dcc);
        (cpu, Some(gpu))
    })
}

/// [`run`], `frame` given each frame's number and free to leave its GPU time
/// unmeasured.
fn run_timed(
    dcc: &DccService,
    hz: f32,
    seconds: f64,
    frame: impl Fn(&DccService, usize) -> (f64, Option<f64>),
) -> Vec<u32> {
    let tx = dcc.event_sender();
    let mut seen = vec![periods(dcc, hz)];
    let mut shown = 0.0;
    let mut number = 0;
    while shown < seconds * 1_000.0 {
        let tick = shown + SHOWN_MS;
        while shown < tick {
            let (cpu, gpu) = frame(dcc, number);
            tx.send(TelemetryEvent::FrameReport(frame_report(cpu, gpu)))
                .expect("the DCC listens");
            shown += cpu.max(gpu.unwrap_or_default());
            number += 1;
        }
        thread::sleep(Duration::from_millis(10));
        let aimed = periods(dcc, hz);
        if seen.last() != Some(&aimed) {
            seen.push(aimed);
        }
    }
    seen
}

/// A started DCC on a display of `hz`, its one agent offering `floor` and
/// `upgrade` milliseconds on the host.
fn on_display(hz: f32, floor: f64, upgrade: f64) -> DccService {
    let (mut dcc, rx) = recording(DccConfig::default());
    dcc.set_display_hz(Some(hz));
    let (agent, _ear) = Speaker::with_upgrade(
        "renderer",
        Duration::from_secs_f64(floor / 1_000.0),
        Duration::from_secs_f64(upgrade / 1_000.0),
    );
    dcc.register_agent(agent, 1.0);
    dcc.start(rx);
    assert!(wait_for(3, || !records(&dcc).is_empty()), "the first round");
    dcc
}

/// An agent offering `rows` for the ones the agent it holds offers.
struct Offering {
    agent: Arc<Mutex<dyn Agent>>,
    rows: Vec<OfferRow>,
}

impl Offering {
    fn agent(&self) -> std::sync::MutexGuard<'_, dyn Agent + 'static> {
        self.agent.lock().expect("the agent's lock")
    }
}

impl Agent for Offering {
    fn id(&self) -> AgentId {
        self.agent().id()
    }
    fn offer(&mut self, request: &OfferRequest) -> Offer {
        Offer {
            rows: self.rows.clone(),
            ..self.agent().offer(request)
        }
    }
    fn apply(
        &mut self,
        epoch: Epoch,
        envelope: Option<&Envelope>,
        pin: Option<StrategyId>,
        allowed: Option<&[StrategyId]>,
    ) {
        self.agent().apply(epoch, envelope, pin, allowed);
    }
    fn report(&self) -> Report {
        self.agent().report()
    }
    fn place(&self) -> Arc<Mutex<Place>> {
        self.agent().place()
    }
}

/// A row of `host` and `gpu` milliseconds.
fn row(id: StrategyId, quality: f32, host: f64, gpu: f64) -> OfferRow {
    OfferRow {
        id,
        cost: Cost {
            time: PerDevice {
                cpu: Duration::from_secs_f64(host / 1_000.0),
                gpu: Duration::from_secs_f64(gpu / 1_000.0),
                ..PerDevice::default()
            },
            ..Cost::default()
        },
        quality,
        confidence: CostBasis::Quoted,
    }
}

/// The row the last round planned for `agent`, its floor before any.
fn planned(dcc: &DccService, agent: &'static str) -> StrategyId {
    (records(dcc).last())
        .and_then(|record| {
            (record.decision.planned.iter())
                .find(|(id, _)| *id == AgentId::new(agent))
                .map(|(_, row)| *row)
        })
        .unwrap_or(StrategyId::LowPower)
}

/// **The running DCC gives the longer frame back once a load has passed.**
///
/// At 60 Hz, 25 ms spent outside the agents take the setpoint to two periods.
/// The load passed, the upgrade fills the longer frame, but the last round's
/// floors would fit one period: after the hold the setpoint is one again.
#[test]
fn the_running_dcc_gives_the_longer_frame_back_once_a_load_has_passed() {
    let mut dcc = on_display(60.0, 2.0, 20.0);
    let agent = |dcc: &DccService| if upgraded(dcc, "renderer") { 20.0 } else { 2.0 };

    let loaded = run(&dcc, 60.0, 3.0, |dcc| (agent(dcc) + 25.0, 1.0));
    let relieved = run(&dcc, 60.0, 12.0, |dcc| (agent(dcc) + 1.0, 1.0));
    dcc.stop();

    assert_eq!(loaded, [1, 2], "under the load");
    assert_eq!(relieved, [2, 1], "the load passed");
}

/// **A machine its GPU holds settles on one pace.**
///
/// At 144 Hz the GPU takes 10 ms a frame outside the agents, and the only agent
/// 1 ms of the host, or 10 with its upgrade: no frame can last under 10 ms, so
/// two periods, 13.9 ms, are the pace. In the longer frame the upgrade runs
/// beside the GPU's work and hides it; the pace never comes back to 6.9 ms.
#[test]
fn a_machine_its_gpu_holds_settles_on_one_pace() {
    let mut dcc = on_display(144.0, 1.0, 10.0);

    let seen = run(&dcc, 144.0, 15.0, |dcc| {
        (if upgraded(dcc, "renderer") { 10.0 } else { 1.0 }, 10.0)
    });
    dcc.stop();

    assert_eq!(seen, [1, 2], "the periods aimed for, in order");
}

/// **A machine the governor can lower no further takes a longer frame.**
///
/// At 144 Hz a frame spends 8 ms outside the agents, more than a period, and the
/// agent 1 ms, or 1.5 with its upgrade. The multiplier at its minimum still
/// lends 2.1 ms, which fits the upgrade: the governor has nothing left to
/// lower, no row could make the frame fit, and the pace gives it two periods.
#[test]
fn a_machine_the_governor_can_lower_no_further_takes_a_longer_frame() {
    let mut dcc = on_display(144.0, 1.0, 1.5);

    let seen = run(&dcc, 144.0, 10.0, |dcc| {
        (if upgraded(dcc, "renderer") { 9.5 } else { 9.0 }, 1.0)
    });
    let multiplier = dcc.get_context().global_budget_multiplier;
    dcc.stop();

    assert_eq!(
        seen.last(),
        Some(&2),
        "every frame misses the 6.9 ms aimed for, at a multiplier of {multiplier}: {seen:?}"
    );
}

/// **No round is lent a frame past 50 ms on the way to a slower display.**
///
/// A machine late at its floor stops at 12 periods of a 240 Hz display, 50 ms.
/// The window moved to a 60 Hz one, those periods would last 200 ms: no round
/// opens at more than 50.
#[test]
fn no_round_is_lent_past_fifty_milliseconds_on_the_way_to_a_slower_display() {
    let mut dcc = on_display(240.0, 40.0, 100.0);
    let slowest = run(&dcc, 240.0, 40.0, |_| (60.0, 1.0));

    dcc.set_display_hz(Some(60.0));
    run(&dcc, 60.0, 2.0, |_| (60.0, 1.0));
    let settled = periods(&dcc, 60.0);
    dcc.stop();
    let longest = records(&dcc)
        .iter()
        .map(|record| record.decision.target)
        .max();

    assert_eq!(slowest.last(), Some(&12), "50 ms at 240 Hz: {slowest:?}");
    assert_eq!(settled, 3, "50 ms at 60 Hz");
    assert!(
        longest.is_some_and(|longest| longest < Duration::from_millis(51)),
        "a round was opened for a frame of {longest:?}"
    );
}

/// **The frames of a stopped replay move no pace.**
///
/// Late frames run under a replay whose epochs leave no lever. The replay is
/// stopped and no frame runs after it: nothing was measured of the live engine,
/// and the setpoint stays at one period.
#[test]
fn the_frames_of_a_stopped_replay_move_no_pace() {
    let (mut dcc, rx) = recording(DccConfig::default());
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    dcc.register_agent(agent, 1.0);
    let epochs: Vec<EpochRecord> = (1..=1_000)
        .map(|epoch| {
            record(allocation(
                epoch,
                Trigger::Refresh,
                vec![(AgentId::new("renderer"), cpu_envelope(2_000))],
            ))
        })
        .collect();
    dcc.replay_decisions(DecisionTrace { epochs });
    let tx = dcc.event_sender();
    dcc.start(rx);
    burst(&tx, 20, 40.0);
    // Sent after the frames: once read, so are they.
    tx.send(TelemetryEvent::FrameReport(frame_report(40.0, Some(1.0))))
        .expect("the DCC listens");
    let ingested = wait_for(3, || dcc.get_context().hardware.gpu_load.is_some());
    let under_replay = dcc.is_replaying() && periods(&dcc, 60.0) == 1;

    dcc.stop_replay();
    let moved = wait_for(1, || periods(&dcc, 60.0) != 1);
    let aimed = dcc.get_context().setpoint;
    dcc.stop();

    assert!(ingested && under_replay, "the replay moves no pace");
    assert!(!moved, "no live frame ran, yet the DCC aims for {aimed:?}");
}

/// **A load leaves no trace in the pace once it has passed.**
///
/// At 60 Hz a frame spends 7 ms outside the agents, and the agent 1 ms, or 9
/// with its upgrade: the governor holds one period with the floor. A load of 40
/// ms takes the machine to three periods, where its lowest multiplier lends 10
/// ms and the upgrade still runs. The load passed, one period lends 5 ms at the
/// lowest, never the upgrade: the machine is back at the period it held.
#[test]
fn a_load_leaves_no_trace_in_the_pace_once_it_has_passed() {
    let mut dcc = on_display(60.0, 1.0, 9.0);
    let agent = |dcc: &DccService| if upgraded(dcc, "renderer") { 9.0 } else { 1.0 };

    let before = run(&dcc, 60.0, 8.0, |dcc| (agent(dcc) + 7.0, 1.0));
    let loaded = run(&dcc, 60.0, 6.0, |dcc| (agent(dcc) + 40.0, 1.0));
    let relieved = run(&dcc, 60.0, 30.0, |dcc| (agent(dcc) + 7.0, 1.0));
    dcc.stop();

    assert_eq!(before, [1], "the machine holds one period");
    assert_eq!(loaded, [1, 2, 3], "under the load");
    assert_eq!(relieved, [3, 2, 1], "the load passed");
}

/// **A frame whose GPU time was not read says nothing of the GPU.**
///
/// At 144 Hz the GPU takes 10 ms a frame outside the agents, and the reading of
/// every other frame does not come: those frames report the host alone. The GPU
/// holds two periods all the same, and the pace stays there.
#[test]
fn a_frame_whose_gpu_time_was_not_read_says_nothing_of_the_gpu() {
    let mut dcc = on_display(144.0, 1.0, 4.0);

    let seen = run_timed(&dcc, 144.0, 20.0, |dcc, number| {
        let host = if upgraded(dcc, "renderer") { 7.0 } else { 4.0 };
        (host, (number % 2 == 0).then_some(10.0))
    });
    dcc.stop();

    assert_eq!(seen, [1, 2], "the periods aimed for, in order");
}

/// **A row the longer frame moves to the GPU still counts in the shorter one.**
///
/// At 144 Hz a frame spends 5.2 ms of the host outside the agents. The agent's
/// floor takes 1 ms of it, its middle row 1.8, which the lowest multiplier still
/// lends: 7 ms, late, so two periods. There its best row runs, 1 ms of the host
/// and 7 of the GPU; at one period the middle one would run again, late again.
#[test]
fn a_row_the_longer_frame_moves_to_the_gpu_still_counts_in_the_shorter_one() {
    let (mut dcc, rx) = recording(DccConfig::default());
    dcc.set_display_hz(Some(144.0));
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(1));
    let rows = vec![
        row(StrategyId::LowPower, 0.4, 1.0, 0.0),
        row(StrategyId::Balanced, 0.7, 1.8, 0.0),
        row(StrategyId::HighPerformance, 1.0, 1.0, 7.0),
    ];
    dcc.register_agent(Arc::new(Mutex::new(Offering { agent, rows })), 1.0);
    dcc.start(rx);
    assert!(wait_for(3, || !records(&dcc).is_empty()), "the first round");

    let seen = run(&dcc, 144.0, 25.0, |dcc| {
        let (host, gpu) = match planned(dcc, "renderer") {
            StrategyId::Balanced => (1.8, 0.1),
            StrategyId::HighPerformance => (1.0, 7.0),
            _ => (1.0, 0.1),
        };
        (host + 5.2, gpu)
    });
    dcc.stop();

    assert_eq!(seen, [1, 2], "the periods aimed for, in order");
}

/// **A replay of one epoch filed while the DCC ticks ends in a live round.**
///
/// The registry held, the DCC waits in the middle of a tick, its governor done;
/// a replay of one epoch filed there is lent in that same tick. The trace run
/// out, a round opens for the engine as it is.
#[test]
fn a_replay_filed_in_the_middle_of_a_tick_ends_in_a_live_round() {
    let (mut dcc, rx) = recording(DccConfig {
        refresh_every_ticks: 0,
        ..DccConfig::default()
    });
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    dcc.register_agent(agent, 1.0);
    dcc.start(rx);
    assert!(wait_for(3, || !records(&dcc).is_empty()), "the first round");

    let registry = Arc::clone(dcc.agent_registry());
    let held = registry.lock().expect("the registry lock");
    // Several ticks: the DCC has reached the registry, and waits for it.
    thread::sleep(Duration::from_millis(100));
    let rounds = records(&dcc).len();
    let lent = allocation(
        500,
        Trigger::Refresh,
        vec![(AgentId::new("renderer"), cpu_envelope(2_000))],
    );
    dcc.replay_decisions(DecisionTrace {
        epochs: vec![record(lent)],
    });
    drop(held);

    let ended = wait_for(3, || !dcc.is_replaying());
    let live = wait_for(2, || records(&dcc).len() > rounds);
    dcc.stop();

    assert!(ended, "the trace runs out");
    assert!(live, "no live round follows the replayed epoch");
}
