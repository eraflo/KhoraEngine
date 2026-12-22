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

//! What the last round says the frame costs: with the rows it planned, and with
//! the ones it would plan at the least target asked.

use super::decision::a_recorded_epoch;
use super::*;
use crate::cost_model::ComplexityClass;
use khora_core::agent::gorna::protocol::Trigger;

use StrategyId::{HighPerformance, LowPower};

/// A path of `n` ms on the host, nothing elsewhere.
fn on_host(n: u64) -> PerDevice<Duration> {
    cpu_cost(1_000 * n).time
}

/// A frame that holds every upgrade of these tests, in ms.
const WIDE: f32 = 40.0;

/// A round for a frame of `target_ms`, asked for no least path.
fn frame(target_ms: f32) -> Ask {
    Ask::of(target_ms, Trigger::Refresh)
}

/// The round of [`frame`], also planned at `least`.
fn with_least(target_ms: f32, least: Duration) -> Ask {
    Ask {
        least_target: Some(least),
        ..frame(target_ms)
    }
}

/// The round of [`frame`], asked for a least path no floor fits: the floors'
/// path.
fn at_the_floors(target_ms: f32) -> Ask {
    with_least(target_ms, us(1))
}

/// `name`, offering a `floor_us` floor and an 8 ms upgrade.
fn upgradable(name: &'static str, floor_us: u64) -> Bidder {
    Bidder::new(
        name,
        vec![
            row(LowPower, floor_us, 0.4),
            row(HighPerformance, 8_000, 1.0),
        ],
        LowPower,
    )
}

/// The round `ask` over `ash`, a 1 ms floor, and `elm`, a 2 ms floor, each with
/// an 8 ms upgrade.
fn round_of_two(arbitrator: &mut GornaArbitrator, ask: &Ask) -> Allocation {
    let agents = [
        shared(upgradable("ash", 1_000)).1,
        shared(upgradable("elm", 2_000)).1,
    ];
    ask.run(arbitrator, &agents)
}

/// A [`Bidder`] whose offers say it runs `current`.
struct Running {
    bidder: Bidder,
    current: StrategyId,
}

impl Agent for Running {
    fn id(&self) -> AgentId {
        self.bidder.id()
    }

    fn offer(&mut self, request: &OfferRequest) -> Offer {
        Offer {
            current: self.current,
            ..self.bidder.offer(request)
        }
    }

    fn apply(
        &mut self,
        epoch: Epoch,
        envelope: Option<&Envelope>,
        pin: Option<StrategyId>,
        allowed: Option<&[StrategyId]>,
    ) {
        self.bidder.apply(epoch, envelope, pin, allowed);
    }

    fn report(&self) -> Report {
        self.bidder.report()
    }

    fn execution_timing(&self) -> ExecutionTiming {
        self.bidder.execution_timing()
    }

    fn place(&self) -> Arc<Mutex<Place>> {
        self.bidder.place()
    }
}

/// `ash`, a 1 ms floor, and `elm`, a 2 ms floor, each with an 8 ms upgrade and
/// saying it runs it.
struct Upgraded {
    /// `ash`, for the test to change.
    ash: Arc<Mutex<Running>>,
    /// Both, as a round asks them.
    agents: [Arc<Mutex<dyn Agent>>; 2],
}

fn both_on_their_upgrades() -> Upgraded {
    let upgraded = |name, floor_us| {
        shared(Running {
            bidder: upgradable(name, floor_us),
            current: HighPerformance,
        })
    };
    let (ash, first) = upgraded("ash", 1_000);
    let (_, second) = upgraded("elm", 2_000);
    Upgraded {
        ash,
        agents: [first, second],
    }
}

/// The row the last round planned for `name`, `None` when it kept its envelope.
fn planned_row(arbitrator: &GornaArbitrator, name: &'static str) -> Option<StrategyId> {
    (arbitrator.planned().iter())
        .find(|(agent, _)| *agent == AgentId::new(name))
        .map(|(_, row)| *row)
}

/// **The least path is the last round's.**
///
/// Unknown before a round, and after one asked for none. Then, at a target no
/// floor fits, the critical path of the floors, 1 + 2 ms, whatever was lent:
/// every upgrade in a 40 ms frame, the floors alone in a 3.5 ms one. A round
/// with one agent less replaces it, and one asked for none clears it.
#[test]
fn the_least_path_is_the_last_rounds() {
    let mut arbitrator = arbitrator();
    assert_eq!(arbitrator.least_path(), None, "before any round");
    round_of_two(&mut arbitrator, &frame(WIDE));
    assert_eq!(arbitrator.least_path(), None, "none was asked");

    let wide = round_of_two(&mut arbitrator, &at_the_floors(WIDE));
    assert!(
        lent_to(&wide, "ash").time.cpu >= ms(8),
        "ash is lent its upgrade: {wide:?}"
    );
    assert_eq!(
        arbitrator.least_path(),
        Some(on_host(3)),
        "every upgrade lent"
    );

    let tight = round_of_two(&mut arbitrator, &at_the_floors(3.5));
    assert!(
        lent_to(&tight, "ash").time.cpu < ms(8),
        "ash is lent its floor: {tight:?}"
    );
    assert_eq!(
        arbitrator.least_path(),
        Some(on_host(3)),
        "the floors alone lent"
    );

    at_the_floors(WIDE).run(&mut arbitrator, &[shared(upgradable("elm", 2_000)).1]);
    assert_eq!(arbitrator.least_path(), Some(on_host(2)), "elm alone");

    round_of_two(&mut arbitrator, &frame(WIDE));
    assert_eq!(arbitrator.least_path(), None, "none is asked any more");
}

/// **A round asked for no least path has none.**
///
/// The same arbitrator plans `ash` and `elm` at a least target, 1 + 2 ms at the
/// floors, then without one: the target of the first round is not planned again.
#[test]
fn without_a_least_target_a_round_has_no_least_path() {
    let mut arbitrator = arbitrator();

    round_of_two(&mut arbitrator, &at_the_floors(WIDE));
    assert_eq!(arbitrator.least_path(), Some(on_host(3)));

    round_of_two(&mut arbitrator, &frame(WIDE));
    assert_eq!(arbitrator.least_path(), None);
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(16)),
        "the rows planned still have theirs"
    );
}

/// **The least path holds the best rows its target still lends.**
///
/// `ash` offers a floor of 1 ms, a cheap upgrade of 2 and a dear one of 8,
/// beside `elm`'s 1 ms. The round plans the dear one in its 40 ms frame. At a
/// least target of 5 ms the cheap one fits and the dear one does not: 2 + 1 ms.
/// At 12 ms the dear one fits, 8 + 1, and at 2.5 the floors alone, 1 + 1.
#[test]
fn the_least_path_holds_the_best_rows_its_target_still_lends() {
    let rows = vec![
        row(LowPower, 1_000, 0.4),
        row(StrategyId::Balanced, 2_000, 0.7),
        row(HighPerformance, 8_000, 1.0),
    ];
    let agents = [
        shared(Bidder::new("ash", rows, LowPower)).1,
        shared(Bidder::single("elm", 1_000)).1,
    ];
    let mut arbitrator = arbitrator();

    for (target, least) in [(ms(5), 3), (ms(12), 9), (us(2_500), 2)] {
        with_least(WIDE, target).run(&mut arbitrator, &agents);

        assert_eq!(arbitrator.least_path(), Some(on_host(least)), "{target:?}");
        assert_eq!(arbitrator.planned_path(), Some(on_host(9)), "{target:?}");
    }
}

/// **A least target changes nothing of what is lent.**
///
/// Two arbitrators run the same rounds, wide, tight, at the floors and
/// `Safety`, one of them also asked for a least path: the allocations, the rows
/// planned and the reasons are the same.
#[test]
fn a_least_target_changes_nothing_of_what_is_lent() {
    let mut plain = arbitrator();
    let mut asked = arbitrator();
    for arbitrator in [&mut plain, &mut asked] {
        teach(arbitrator, "elm", HighPerformance, 8_000, 1.2);
    }

    for (round, target_ms) in [40.0, 12.0, 3.5, 2.0, 40.0].into_iter().enumerate() {
        // Under the floors, between the rows, and over all of them.
        for least in [us(1), ms(12), ms(100)] {
            let with = round_of_two(&mut asked, &with_least(target_ms, least));
            let without = round_of_two(&mut plain, &frame(target_ms));

            let what = format!("round {round} of {target_ms} ms, {least:?} asked");
            assert!(asked.least_path().is_some(), "{what}");
            assert_eq!(with, without, "{what}");
            assert_eq!(asked.in_force(), plain.in_force(), "{what}");
            assert_eq!(asked.planned(), plain.planned(), "{what}");
            assert_eq!(asked.planned_path(), plain.planned_path(), "{what}");
            assert_eq!(asked.why(), plain.why(), "{what}");
            assert_eq!(asked.target(), plain.target(), "{what}");
        }
    }
}

/// **The planned path is the last round's.**
///
/// Unknown before a round. Then the critical path of the rows planned: 8 + 8 ms,
/// both upgrades, in a 40 ms frame; the floors, 1 + 2 ms, in a 3.5 ms one, and
/// in the `Safety` round a 2 ms one opens.
#[test]
fn the_planned_path_is_the_last_rounds() {
    let mut arbitrator = arbitrator();
    assert_eq!(arbitrator.planned_path(), None, "before any round");

    round_of_two(&mut arbitrator, &frame(WIDE));
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(16)),
        "planned {:?}",
        arbitrator.planned()
    );

    round_of_two(&mut arbitrator, &frame(3.5));
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(3)),
        "the floors planned"
    );

    round_of_two(&mut arbitrator, &frame(WIDE));
    let safety = round_of_two(&mut arbitrator, &frame(2.0));
    assert_eq!(safety.trigger, Trigger::Safety);
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(3)),
        "a `Safety` round"
    );
}

/// **A replayed epoch leaves no path.** Its rows were priced when it was
/// recorded: both paths are unknown until the next live round.
#[test]
fn a_replayed_epoch_leaves_no_path() {
    let mut arbitrator = arbitrator();
    round_of_two(&mut arbitrator, &at_the_floors(WIDE));

    arbitrator.reissue(&a_recorded_epoch());
    assert_eq!(arbitrator.least_path(), None);
    assert_eq!(arbitrator.planned_path(), None);

    round_of_two(&mut arbitrator, &at_the_floors(WIDE));
    assert_eq!(arbitrator.least_path(), Some(on_host(3)));
    assert_eq!(arbitrator.planned_path(), Some(on_host(16)));
}

/// **Floors that do not fit the frame still have a path.** 1 + 2 ms in a 2 ms
/// frame opens a `Safety` round, whose least path is 3 ms.
#[test]
fn floors_over_the_target_still_have_a_path() {
    let mut arbitrator = arbitrator();

    let allocation = round_of_two(&mut arbitrator, &at_the_floors(2.0));

    assert_eq!(allocation.trigger, Trigger::Safety);
    assert_eq!(arbitrator.least_path(), Some(on_host(3)));
}

/// **A wave's floors cost its slowest one.** `ash` and `elm` side by side take
/// `elm`'s 2 ms.
#[test]
fn the_least_path_counts_a_wave_by_its_slowest_floor() {
    let mut arbitrator = arbitrator();
    let side_by_side = Ask {
        waves: vec![vec![AgentId::new("ash"), AgentId::new("elm")]],
        ..at_the_floors(WIDE)
    };

    round_of_two(&mut arbitrator, &side_by_side);

    assert_eq!(arbitrator.least_path(), Some(on_host(2)));
}

/// **An agent off the frame adds nothing to the least path.** `ash` runs in the
/// background: `elm`'s 2 ms alone.
#[test]
fn the_least_path_leaves_the_background_out() {
    let agents = [
        shared(upgradable("ash", 1_000).in_the_background()).1,
        shared(upgradable("elm", 2_000)).1,
    ];
    let mut arbitrator = arbitrator();

    at_the_floors(WIDE).run(&mut arbitrator, &agents);

    assert_eq!(arbitrator.least_path(), Some(on_host(2)));
}

/// **The paths are read on each device apart.**
///
/// `ash`'s floor takes 1 ms of the host and 5 of the graphics processor, its
/// upgrade 8 and 6; `elm`'s one row takes 2 ms of the host. At the floors it is 3
/// ms on the host and 5 on the GPU, the planned path 10 and 6.
#[test]
fn the_paths_are_read_on_each_device_apart() {
    let on_both = |id, cpu_us, gpu_ms, quality| {
        let mut row = row(id, cpu_us, quality);
        row.cost.time.gpu = ms(gpu_ms);
        row
    };
    let ash_rows = vec![
        on_both(LowPower, 1_000, 5, 0.4),
        on_both(HighPerformance, 8_000, 6, 1.0),
    ];
    let agents = [
        shared(Bidder::new("ash", ash_rows, LowPower)).1,
        shared(Bidder::single("elm", 2_000)).1,
    ];
    let mut arbitrator = arbitrator();

    at_the_floors(WIDE).run(&mut arbitrator, &agents);

    let path = |cpu, gpu| {
        Some(PerDevice {
            gpu: ms(gpu),
            ..on_host(cpu)
        })
    };
    assert_eq!(arbitrator.least_path(), path(3, 5));
    assert_eq!(arbitrator.planned_path(), path(10, 6));
}

/// **The floors count at the time they are learnt to take.** `elm`'s 2 ms floor
/// ran three times its quote: with `ash`'s 1 ms, the path is 7 ms.
#[test]
fn the_least_path_counts_its_rows_as_learnt() {
    let mut arbitrator = arbitrator();
    teach(&mut arbitrator, "elm", LowPower, 2_000, 3.0);

    round_of_two(&mut arbitrator, &at_the_floors(WIDE));

    let path = arbitrator.least_path().expect("a round ran").cpu;
    assert!(
        path.abs_diff(ms(7)) < us(50),
        "1 + 3 × 2 ms, as measured: {path:?}"
    );
}

/// **A noisy row counts at the time it takes on average.**
///
/// `elm`'s 8 ms upgrade ran 0.9 and 1.1 times its quote in turn. The round
/// plans it with caution, over 9 ms; beside `ash`'s 8 ms the planned path is
/// still about 16 ms, what the frames show.
#[test]
fn a_noisy_row_counts_at_its_mean_in_the_planned_path() {
    let mut arbitrator = arbitrator();
    for run in 0..TAUGHT_RUNS {
        let factor = if run % 2 == 0 { 0.9 } else { 1.1 };
        let report = run_quoting("elm", HighPerformance, 8_000, factor);
        arbitrator.cost_book_mut().observe_report(&report);
    }

    round_of_two(&mut arbitrator, &frame(WIDE));

    assert_eq!(planned_row(&arbitrator, "elm"), Some(HighPerformance));
    let learnt = (arbitrator.corrections().iter())
        .find(|(agent, row, _)| *agent == AgentId::new("elm") && *row == HighPerformance)
        .map(|(_, _, correction)| *correction)
        .expect("the upgrade is corrected");
    let cautious = learnt.planned(arbitrator.planning().caution);
    assert!(cautious > 1.125, "planned with caution: {cautious}");
    let path = arbitrator.planned_path().expect("a round ran").cpu;
    assert!(
        path.abs_diff(ms(16)) < us(100),
        "8 ms, and 8 ms on average: {path:?}"
    );
}

/// **A `Stable` agent counts for the row it runs, not for its envelope.**
///
/// The first round lends `ash` its 8 ms upgrade and slack. The second, the
/// same, keeps that envelope: the path is 8 + 8 ms again, without the slack.
/// `ash` back on its 1 ms floor under that envelope, it is 1 + 8 ms.
#[test]
fn a_stable_agent_counts_for_the_row_it_runs() {
    let Upgraded { ash, agents } = both_on_their_upgrades();
    let mut arbitrator = arbitrator();
    let round = at_the_floors(WIDE).under(under_mode("ash", AdaptationMode::Stable));

    let first = round.run(&mut arbitrator, &agents);
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(16)),
        "the first round"
    );
    let held = lent_to(&first, "ash");
    assert!(held.time.cpu > ms(10), "lent slack: {held:?}");

    let second = round.run(&mut arbitrator, &agents);
    assert_eq!(lent_to(&second, "ash"), held, "`ash` keeps its envelope");
    assert_eq!(planned_row(&arbitrator, "ash"), None);
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(16)),
        "the same round"
    );
    assert_eq!(arbitrator.least_path(), Some(on_host(3)));

    ash.lock().expect("the agent lock").current = LowPower;
    let third = round.run(&mut arbitrator, &agents);
    assert_eq!(lent_to(&third, "ash"), held, "`ash` keeps its envelope");
    assert_eq!(
        arbitrator.planned_path(),
        Some(on_host(9)),
        "`ash` on its floor"
    );
}

/// **A late agent counts for the row it runs, not for its envelope.**
///
/// `ash` answers the second round after its deadline and keeps its envelope,
/// slack included. Its offer still says it runs its 8 ms upgrade: the planned
/// path is 8 + 8 ms. At a least target no floor fits it gives way: 1 + 2 ms.
#[test]
fn a_late_agent_counts_for_the_row_it_runs() {
    let Upgraded { ash, agents } = both_on_their_upgrades();
    let mut arbitrator = arbitrator();
    let first = at_the_floors(WIDE).run(&mut arbitrator, &agents);
    let held = lent_to(&first, "ash");
    assert!(held.time.cpu > ms(10), "lent slack: {held:?}");

    ash.lock().expect("the agent lock").bidder.late = true;
    let second = at_the_floors(WIDE).run(&mut arbitrator, &agents);

    assert_eq!(second.late, vec![AgentId::new("ash")]);
    assert_eq!(lent_to(&second, "ash"), held, "`ash` keeps its envelope");
    assert_eq!(arbitrator.planned_path(), Some(on_host(16)));
    assert_eq!(arbitrator.least_path(), Some(on_host(3)));
}

/// **The growth a round expects is not in its paths.**
///
/// `ash`'s workload rises from 100 to 120 in 2 s: followed over the 5 s
/// horizon, its upgrade is planned at 170 / 120 of its 8 ms. The path says
/// what the rows take now, 8 + 8 ms.
#[test]
fn the_growth_expected_is_left_out_of_the_planned_path() {
    let ash = AgentId::new("ash");
    let Upgraded { agents, .. } = both_on_their_upgrades();
    let mut arbitrator = arbitrator();
    arbitrator.planner = Planner::new(PlanningConfig {
        follow_trends: true,
        ..PlanningConfig::default()
    });
    let planner = arbitrator.planner_mut();
    planner.observe_class(ash, ComplexityClass::Linear);
    for second in 0..3 {
        let report = run_quoting("ash", HighPerformance, 100 + 10 * second, 1.0);
        planner.observe_report(&report, Duration::from_secs(second));
    }

    let grown = at_the_floors(WIDE).run(&mut arbitrator, &agents);

    assert!(
        arbitrator.planning().growth_of(ash) > 1.4,
        "the round expects `ash` to grow: {:?}",
        arbitrator.planning()
    );
    assert!(
        lent_to(&grown, "ash").time.cpu > us(11_300),
        "`ash` is lent the growth: {grown:?}"
    );
    assert_eq!(arbitrator.planned_path(), Some(on_host(16)));
    assert_eq!(arbitrator.least_path(), Some(on_host(3)));
}

/// **An agent that offered nothing counts in the least path alone.**
///
/// `ash`, busy through the second round, keeps its envelope. What it runs in it
/// is unknown: the least path holds the whole envelope beside `elm`'s 2 ms, the
/// planned path `elm`'s 8 ms alone, so a frame's time beyond the agents is read
/// too long rather than too short.
#[test]
fn an_agent_that_offered_nothing_counts_in_the_least_path_alone() {
    let Upgraded { ash, agents } = both_on_their_upgrades();
    let mut arbitrator = GornaArbitrator::new(ms(5));
    let first = at_the_floors(WIDE).run(&mut arbitrator, &agents);
    let held = lent_to(&first, "ash");

    let busy = ash.lock().expect("the agent lock");
    let second = at_the_floors(WIDE).run(&mut arbitrator, &agents);
    drop(busy);

    assert_eq!(arbitrator.offers().len(), 1, "`elm` alone offered");
    assert_eq!(lent_to(&second, "ash"), held, "`ash` keeps its envelope");
    assert_eq!(planned_row(&arbitrator, "elm"), Some(HighPerformance));
    assert_eq!(arbitrator.planned_path(), Some(on_host(8)));
    let least = arbitrator.least_path().expect("a round ran").cpu;
    assert!(
        least.abs_diff(held.time.cpu + ms(2)) <= us(1),
        "{held:?} beside 2 ms: {least:?}"
    );
}
