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

//! The cost book: what the DCC learns of each (agent, row), and what a round
//! makes of it, from the planned host time to the envelope lent in quoted units.

use super::*;
use crate::gorna::arbiter::Arbiter;
use crate::gorna::cost_book::{planned_factor, CostBook, CostBookConfig};
use crate::gorna::planning::{z_of, PlanningConfig};
use khora_core::agent::gorna::protocol::Trigger;
use khora_core::agent::gorna::{Correction, Planning};
use khora_core::lane::cost::PerLink;

use StrategyId::{Balanced, HighPerformance, LowPower};

const ASH: AgentId = AgentId::new("ash");
const ELM: AgentId = AgentId::new("elm");

/// A book of the default settings.
fn book() -> CostBook {
    CostBook::new(CostBookConfig::default())
}

/// The next draw of `state` (xorshift64), uniform in [-1, 1].
fn draw(state: &mut u64) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// A generator's first state.
const SEED: u64 = 0x2545_F491_4F6C_DD1D;

/// Feeds `book` `runs` runs of `agent`'s `row`, each taking `factor` times
/// its quote.
///
/// Each run quotes between 0.5 and 1.5 ms on the host, as a lane's quote
/// follows its workload, and takes its factor within ±`noise`, relative.
fn run(
    book: &mut CostBook,
    agent: AgentId,
    row: StrategyId,
    factor: f64,
    noise: f64,
    runs: usize,
    state: &mut u64,
) {
    for _ in 0..runs {
        let quoted_us = 1_000.0 + 500.0 * draw(state);
        let measured_us = quoted_us * factor * (1.0 + noise * draw(state));
        book.observe(
            agent,
            row,
            Duration::from_secs_f64(quoted_us / 1e6),
            Duration::from_secs_f64(measured_us / 1e6),
        );
    }
}

// ── What the book learns ──────────────────────────────────────────

/// **The book converges to a linear cost.**
///
/// A row whose runs take 1.5 times what they quote, within ±5 %, is learned at
/// 1.5 within 0.04, and its spread narrows as runs come: below the prior after
/// five runs, narrower still after two hundred, never zero while the runs vary.
/// The default book forgets each older run by 0.95 a run, starts from a spread
/// of 0.5, and halves a row's own estimate every 120 runs of its agent it
/// misses.
#[test]
fn rls_converges_to_a_linear_cost() {
    assert_eq!(
        CostBookConfig::default(),
        CostBookConfig {
            forgetting: 0.95,
            prior_spread: 0.5,
            stale_half_life: 120,
        }
    );
    let mut book = book();
    assert_eq!(book.config(), CostBookConfig::default());
    let mut state = SEED;

    run(&mut book, ASH, Balanced, 1.5, 0.05, 5, &mut state);
    let early = book.correction(ASH, Balanced);
    run(&mut book, ASH, Balanced, 1.5, 0.05, 195, &mut state);
    let late = book.correction(ASH, Balanced);

    assert!(
        (late.factor - 1.5).abs() < 0.04,
        "runs of 1.5 × their quote: {late:?}"
    );
    assert!(early.spread < 0.5, "five runs narrow the prior: {early:?}");
    assert!(
        late.spread < early.spread,
        "more runs, a narrower spread: {early:?} then {late:?}"
    );
    assert!(late.spread > 0.0, "the runs still vary: {late:?}");
}

/// **The book follows a change of cost.**
///
/// A row learned at 1 over a hundred runs then costs twice its quote: ten runs
/// later its factor has moved past 1.2, sixty runs later it is within 0.1 of 2.
/// A book that forgets nothing (λ = 1), fed the same runs, is still more than
/// 0.3 from 2: the forgetting is what follows the change.
#[test]
fn the_book_follows_a_change_of_cost() {
    let mut forgetting = book();
    let mut state = SEED;
    run(&mut forgetting, ASH, Balanced, 1.0, 0.0, 100, &mut state);
    run(&mut forgetting, ASH, Balanced, 2.0, 0.0, 10, &mut state);
    let moving = forgetting.correction(ASH, Balanced);
    run(&mut forgetting, ASH, Balanced, 2.0, 0.0, 50, &mut state);
    let followed = forgetting.correction(ASH, Balanced);

    assert!(
        moving.factor > 1.2,
        "ten runs at twice the quote move it: {moving:?}"
    );
    assert!(
        (followed.factor - 2.0).abs() < 0.1,
        "sixty runs at twice the quote: {followed:?}"
    );

    let mut never = CostBook::new(CostBookConfig {
        forgetting: 1.0,
        ..CostBookConfig::default()
    });
    let mut state = SEED;
    run(&mut never, ASH, Balanced, 1.0, 0.0, 100, &mut state);
    run(&mut never, ASH, Balanced, 2.0, 0.0, 60, &mut state);
    let remembered = never.correction(ASH, Balanced);
    assert!(
        (remembered.factor - 2.0).abs() > 0.3,
        "a book that forgets nothing still weighs the hundred runs at 1: {remembered:?}"
    );
}

/// **A row never run plans at its agent's mean correction.**
///
/// `ash`'s floor is learned at 2 from steady runs, its `Balanced` at 3 from
/// runs spread ±20 %: its `HighPerformance`, never run, is corrected by their
/// mean factor and their mean spread — it can only be learned by running it, so
/// it is not held back by a prior of its own. An agent with no learned row
/// plans at its quotes: factor 1, no spread, whatever book settings name it.
/// (The book relaxes no estimate here, so the floor, unrun while `Balanced`
/// runs, keeps what it learned.)
#[test]
fn a_row_never_run_plans_at_its_agents_mean_correction() {
    let mut book = CostBook::new(CostBookConfig {
        forgetting: 0.95,
        prior_spread: 0.8,
        stale_half_life: 0,
    });
    let mut state = SEED;
    run(&mut book, ASH, LowPower, 2.0, 0.0, 60, &mut state);
    run(&mut book, ASH, Balanced, 3.0, 0.2, 60, &mut state);
    let (low, mid) = (
        book.correction(ASH, LowPower),
        book.correction(ASH, Balanced),
    );
    assert!((low.factor - 2.0).abs() < 1e-3, "{low:?}");
    assert!((mid.factor - 3.0).abs() < 0.1, "{mid:?}");
    assert!(
        mid.spread > low.spread,
        "noisy runs spread wider: {low:?}, {mid:?}"
    );

    let never = book.correction(ASH, HighPerformance);

    assert!(
        (never.factor - (low.factor + mid.factor) / 2.0).abs() < 1e-12,
        "the mean factor of {low:?} and {mid:?}: {never:?}"
    );
    assert!(
        (never.spread - (low.spread + mid.spread) / 2.0).abs() < 1e-12,
        "the mean spread of {low:?} and {mid:?}: {never:?}"
    );
    assert_eq!(
        book.correction(ELM, Balanced),
        Correction::default(),
        "an agent with nothing learned plans at its quotes"
    );
    assert_eq!(
        self::book().correction(ELM, LowPower),
        Correction {
            factor: 1.0,
            spread: 0.0,
            runs: 0,
        },
        "the default book, before any run"
    );
}

/// **Each row learns its own correction.**
///
/// `ash`'s floor costs its quote and its `HighPerformance` twice its quote:
/// - forty runs of the floor, then forty of the upgrade, learn 1 and 2
///   apart; the upgrade's runs leave the floor's correction as it was;
/// - runs alternating between the two, one switch a run, still learn them
///   apart;
/// - `elm`'s floor, costing three times its quote, leaves `ash`'s alone.
///
/// The book here relaxes no estimate, so what is checked is what each row
/// learned from its own runs: how an estimate unrun drifts back to its
/// agent's mean is `a_row_long_unrun_returns_to_its_agents_mean`.
#[test]
fn each_row_learns_its_own_correction() {
    let mut book = CostBook::new(CostBookConfig {
        stale_half_life: 0,
        ..CostBookConfig::default()
    });
    let mut state = SEED;
    run(&mut book, ASH, LowPower, 1.0, 0.02, 40, &mut state);
    let floor = book.correction(ASH, LowPower);
    run(&mut book, ASH, HighPerformance, 2.0, 0.02, 40, &mut state);
    let upgrade = book.correction(ASH, HighPerformance);

    assert!((floor.factor - 1.0).abs() < 0.03, "{floor:?}");
    assert!((upgrade.factor - 2.0).abs() < 0.05, "{upgrade:?}");
    assert_eq!(
        book.correction(ASH, LowPower),
        floor,
        "the upgrade's runs leave the floor's correction"
    );

    for _ in 0..60 {
        run(&mut book, ASH, LowPower, 1.0, 0.02, 1, &mut state);
        run(&mut book, ASH, HighPerformance, 2.0, 0.02, 1, &mut state);
    }
    let (floor, upgrade) = (
        book.correction(ASH, LowPower),
        book.correction(ASH, HighPerformance),
    );
    assert!(
        (floor.factor - 1.0).abs() < 0.03,
        "a switch every run: {floor:?}"
    );
    assert!(
        (upgrade.factor - 2.0).abs() < 0.05,
        "a switch every run: {upgrade:?}"
    );

    run(&mut book, ELM, LowPower, 3.0, 0.0, 40, &mut state);
    assert_eq!(
        book.correction(ASH, LowPower),
        floor,
        "another agent's row is its own"
    );
    assert!((book.correction(ELM, LowPower).factor - 3.0).abs() < 1e-3);
}

/// Returns `ash`'s `row` reported once, on the first run of a layer just
/// installed: it carries the time its preparation took.
///
/// The run quotes 1 ms on the host and takes `factor` times that.
fn warm_up(row: StrategyId, factor: f64) -> Report {
    Report {
        switch: Some(ms(4)),
        ..run_quoting("ash", row, 1_000, factor)
    }
}

/// **A layer's first run teaches nothing.**
///
/// The first run of a layer just installed runs cold — pipelines and caches
/// still to fill — so the report carrying its preparation time is no measure of
/// the row:
/// - `ash`'s floor learned at 2 and its `HighPerformance` at 3; two hundred
///   and forty first runs of its `Balanced` at ×50 leave `Balanced` never
///   run (the mean of the two), and age neither learned row: each reads
///   exactly as before;
/// - a first run of the learned `HighPerformance` at ×300 leaves it as it
///   was;
/// - the same report without its preparation time teaches as any run.
#[test]
fn a_layers_first_run_teaches_nothing() {
    let mut book = book();
    let mut state = SEED;
    run(&mut book, ASH, LowPower, 2.0, 0.0, 60, &mut state);
    run(&mut book, ASH, HighPerformance, 3.0, 0.0, 60, &mut state);
    let (floor, best) = (
        book.correction(ASH, LowPower),
        book.correction(ASH, HighPerformance),
    );
    let never = book.correction(ASH, Balanced);

    for _ in 0..240 {
        book.observe_report(&warm_up(Balanced, 50.0));
    }
    book.observe_report(&warm_up(HighPerformance, 300.0));

    assert_eq!(
        book.correction(ASH, Balanced),
        never,
        "first runs leave a row never run"
    );
    assert_eq!(
        book.correction(ASH, LowPower),
        floor,
        "first runs are no runs of the agent: they age no row"
    );
    assert_eq!(
        book.correction(ASH, HighPerformance),
        best,
        "a first run teaches a learned row nothing"
    );

    let warm = Report {
        switch: None,
        ..warm_up(Balanced, 50.0)
    };
    for _ in 0..30 {
        book.observe_report(&warm);
    }
    let learned = book.correction(ASH, Balanced);
    assert!(
        (learned.factor - 50.0).abs() < 0.5,
        "runs past the first teach: {learned:?}"
    );
}

/// **A row long unrun returns to its agent's mean.**
///
/// `ash`'s `Balanced` is learned at 300 over ten runs, then only its floor
/// runs, at 20. Each run of the agent it misses weighs `Balanced`'s own
/// estimate down — half every 120 — the rest going to its agent's other learned
/// rows, here the floor:
/// - another agent's runs are not `ash`'s: they age none of its rows;
/// - after 120 runs of the floor, `Balanced` is halfway: about 160;
/// - after 1 200, within 3 % of 20, its spread the floor's within 0.005;
/// - one run of `Balanced` again, at 300, sets it back on its own estimate;
/// - a book whose half-life is 0 never relaxes: after 1 200 runs of the
///   floor, `Balanced` still reads 300.
#[test]
fn a_row_long_unrun_returns_to_its_agents_mean() {
    let teach = |book: &mut CostBook, state: &mut u64| {
        run(book, ASH, Balanced, 300.0, 0.0, 10, state);
    };
    let mut book = book();
    let mut state = SEED;
    teach(&mut book, &mut state);
    assert!((book.correction(ASH, Balanced).factor - 300.0).abs() < 1e-3);

    run(&mut book, ELM, LowPower, 5.0, 0.0, 1_200, &mut state);
    assert!(
        (book.correction(ASH, Balanced).factor - 300.0).abs() < 1e-3,
        "`elm`'s runs are not `ash`'s: {:?}",
        book.correction(ASH, Balanced)
    );

    run(&mut book, ASH, LowPower, 20.0, 0.0, 120, &mut state);
    let halfway = book.correction(ASH, Balanced);
    assert!(
        (halfway.factor - 160.0).abs() < 1.0,
        "half of 300 and half of 20 after 120 runs: {halfway:?}"
    );

    run(&mut book, ASH, LowPower, 20.0, 0.0, 1_080, &mut state);
    let (relaxed, floor) = (
        book.correction(ASH, Balanced),
        book.correction(ASH, LowPower),
    );
    assert!(
        (relaxed.factor - 20.0).abs() / 20.0 < 0.03,
        "after 1 200 runs of the floor, the floor's 20: {relaxed:?}"
    );
    assert!(
        (relaxed.spread - floor.spread).abs() < 0.005,
        "and its spread: {relaxed:?}, {floor:?}"
    );

    run(&mut book, ASH, Balanced, 300.0, 0.0, 1, &mut state);
    let rerun = book.correction(ASH, Balanced);
    assert!(
        (rerun.factor - 300.0).abs() < 1.0,
        "run again, its own estimate: {rerun:?}"
    );

    let mut never = CostBook::new(CostBookConfig {
        stale_half_life: 0,
        ..CostBookConfig::default()
    });
    let mut state = SEED;
    teach(&mut never, &mut state);
    run(&mut never, ASH, LowPower, 20.0, 0.0, 1_200, &mut state);
    assert!(
        (never.correction(ASH, Balanced).factor - 300.0).abs() < 1e-3,
        "a half-life of 0 never relaxes: {:?}",
        never.correction(ASH, Balanced)
    );
}

/// **A run that quoted no host time teaches nothing.**
///
/// Runs of a row quoting no time leave it as never run; so do reports with no
/// workload, or a workload of zero. A report's workload is the host time its
/// row quoted, in µs, and only its host time is read: thirty reports quoting 1
/// ms that took 2 ms on the host and 50 ms on the graphics processor learn 2.
#[test]
fn a_run_that_quoted_no_host_time_teaches_nothing() {
    let mut book = book();
    // Never run, by an agent with nothing learned: planned at its quote.
    let never = Correction::default();
    for _ in 0..20 {
        book.observe(ASH, LowPower, Duration::ZERO, ms(3));
    }
    assert_eq!(book.correction(ASH, LowPower), never, "no quote, no run");

    let mut report = run_quoting("ash", LowPower, 1_000, 2.0);
    report.measured.gpu = ms(50);
    for workload in [None, Some(0.0)] {
        let unquoted = Report {
            workload,
            ..report.clone()
        };
        for _ in 0..20 {
            book.observe_report(&unquoted);
        }
    }
    assert_eq!(
        book.correction(ASH, LowPower),
        never,
        "no workload, or none quoted"
    );

    for _ in 0..30 {
        book.observe_report(&report);
    }
    let learned = book.correction(ASH, LowPower);
    assert!(
        (learned.factor - 2.0).abs() < 1e-3,
        "2 ms on the host for 1 ms quoted, whatever the graphics processor took: {learned:?}"
    );
}

/// **The book corrects every row it is offered.**
///
/// Offers of `ash` (its floor learned at 2, its `Balanced` never run) and `elm`
/// (nothing learned): one correction per offered row, each the book's own for
/// that row.
#[test]
fn the_book_corrects_every_row_it_is_offered() {
    let mut book = book();
    let mut state = SEED;
    run(&mut book, ASH, LowPower, 2.0, 0.0, 60, &mut state);
    let offers = [
        offer(
            "ash",
            vec![row(LowPower, 1_000, 0.4), row(Balanced, 3_000, 0.7)],
            LowPower,
        ),
        offer("elm", vec![row(LowPower, 500, 0.5)], LowPower),
    ];

    let corrections = book.corrections(&offers);

    assert_eq!(corrections.len(), 3, "{corrections:?}");
    for (agent, row) in [(ASH, LowPower), (ASH, Balanced), (ELM, LowPower)] {
        let named = (corrections.iter())
            .find(|(named, id, _)| *named == agent && *id == row)
            .map(|(_, _, correction)| *correction);
        assert_eq!(
            named,
            Some(book.correction(agent, row)),
            "{agent}'s {row:?} in {corrections:?}"
        );
    }
}

/// **An own row's correction counts its runs.**
///
/// - `ash`'s floor run 180 times counts 180; its `Balanced`, run 10 times
///   then left while the floor ran, counts its own 10 though its factor is
///   relaxed toward the floor's;
/// - a row seeded from a profile learnt over 50 runs counts 50 before any
///   run here, and 51 after one;
/// - the corrections of an offer count the same.
#[test]
fn an_own_rows_correction_counts_its_runs() {
    let mut book = book();
    let mut state = SEED;
    run(&mut book, ASH, LowPower, 2.0, 0.0, 60, &mut state);
    run(&mut book, ASH, Balanced, 300.0, 0.0, 10, &mut state);
    run(&mut book, ASH, LowPower, 2.0, 0.0, 120, &mut state);

    assert_eq!(book.correction(ASH, LowPower).runs, 180);
    let balanced = book.correction(ASH, Balanced);
    assert!(
        balanced.factor < 290.0,
        "relaxed toward the floor: {balanced:?}"
    );
    assert_eq!(balanced.runs, 10, "its own runs: {balanced:?}");

    let offers = [offer(
        "ash",
        vec![row(LowPower, 1_000, 0.4), row(Balanced, 3_000, 0.7)],
        LowPower,
    )];
    let runs: Vec<_> = (book.corrections(&offers).iter())
        .map(|(_, row, correction)| (*row, correction.runs))
        .collect();
    assert_eq!(runs, vec![(LowPower, 180), (Balanced, 10)]);

    let mut seeded = self::book();
    seeded.seed(
        &[khora_core::agent::gorna::ProfileRow {
            agent: "ash".to_owned(),
            row: Balanced,
            factor: 3.0,
            spread: 0.3,
            runs: 50,
        }],
        &[ASH],
    );
    assert_eq!(
        seeded.correction(ASH, Balanced).runs,
        50,
        "the profile's runs count"
    );
    steady_run(&mut seeded, ASH, Balanced, 1.0);
    assert_eq!(seeded.correction(ASH, Balanced).runs, 51, "and one here");
}

/// **A borrowed correction, and the default one, count no run.**
///
/// `ash`'s floor is run 60 times: its `HighPerformance`, never run, borrows
/// the floor's factor but counts 0 runs, and `elm`, of which nothing was
/// learnt, is planned at its quotes with 0 runs. The corrections of their
/// offers count the same.
#[test]
fn a_borrowed_or_default_correction_counts_no_run() {
    let mut book = book();
    let mut state = SEED;
    run(&mut book, ASH, LowPower, 2.0, 0.0, 60, &mut state);

    let borrowed = book.correction(ASH, HighPerformance);
    assert!(
        (borrowed.factor - 2.0).abs() < 1e-3,
        "the floor's factor: {borrowed:?}"
    );
    assert_eq!(borrowed.runs, 0, "never run itself: {borrowed:?}");
    let unknown = book.correction(ELM, LowPower);
    assert_eq!(unknown, Correction::default());
    assert_eq!(unknown.runs, 0);

    let offers = [
        offer("ash", vec![row(HighPerformance, 3_000, 1.0)], LowPower),
        offer("elm", vec![row(LowPower, 500, 0.5)], LowPower),
    ];
    let corrections = book.corrections(&offers);
    assert_eq!(corrections.len(), 2, "{corrections:?}");
    assert!(
        corrections
            .iter()
            .all(|(_, _, correction)| correction.runs == 0),
        "{corrections:?}"
    );
}

// ── What a round makes of it ──────────────────────────────────────

/// The row an agent offering `rows` runs within `envelope`: the best
/// quality whose own quote fits it, else its floor (the first row).
fn chosen_on_quotes(rows: &[OfferRow], envelope: &Envelope) -> StrategyId {
    rows.iter()
        .filter(|row| fits(&row.cost, envelope))
        .max_by(|a, b| a.quality.total_cmp(&b.quality))
        .map_or(rows[0].id, |row| row.id)
}

/// A row of `cpu_us` on the host and `gpu_us` on the graphics processor.
fn row_on_both(id: StrategyId, cpu_us: u64, gpu_us: u64, quality: f32) -> OfferRow {
    let mut row = row(id, cpu_us, quality);
    row.cost.time.gpu = us(gpu_us);
    row
}

/// **Only the host time is corrected.**
///
/// `ash`'s floor runs twice the host time it quotes:
/// - quoting 2 ms on the host and 6 ms on the graphics processor, it is
///   planned at about 4.4 ms and 6 ms in a 10 ms frame: the round is not
///   `Safety` (corrected on the graphics processor too, it would be 13 ms),
///   and the envelope lends it at least its 6 ms there;
/// - quoting 6 ms on the host and 2 ms on the graphics processor, its host
///   time is over 12 ms: the round is `Safety`, where its quote alone fits.
#[test]
fn only_the_host_time_is_corrected() {
    let frame = |rows: Vec<OfferRow>, taught: bool| {
        let (_, agent) = shared(Bidder::new("ash", rows, LowPower));
        let mut arbitrator = arbitrator();
        if taught {
            let quoted_us = 2_000;
            teach(&mut arbitrator, "ash", LowPower, quoted_us, 2.0);
        }
        Ask::of(10.0, Trigger::Refresh).run(&mut arbitrator, &[agent])
    };
    let busy_host = || vec![row_on_both(LowPower, 6_000, 2_000, 0.4)];
    let busy_gpu = || vec![row_on_both(LowPower, 2_000, 6_000, 0.4)];
    assert_eq!(
        frame(busy_host(), false).trigger,
        Trigger::Refresh,
        "quoted, 6 ms fit 10 ms"
    );

    let gpu_bound = frame(busy_gpu(), true);
    assert_eq!(
        gpu_bound.trigger,
        Trigger::Refresh,
        "the graphics processor's 6 ms stay as quoted: {gpu_bound:?}"
    );
    let lent = lent_to(&gpu_bound, "ash");
    assert!(
        lent.time.gpu >= ms(6),
        "the graphics processor's time is lent as quoted: {lent:?}"
    );

    let host_bound = frame(busy_host(), true);
    assert_eq!(
        host_bound.trigger,
        Trigger::Safety,
        "the host's 6 ms run as 12: {host_bound:?}"
    );
}

/// Teaches `arbitrator`'s cost book that `name`'s `row` runs at a factor near
/// 1, its runs spread widely around it.
///
/// The row quotes `quoted_us` µs on the host and runs alternately 0.4 and 1.6
/// times its quote.
fn teach_widely_spread(
    arbitrator: &mut GornaArbitrator,
    name: &'static str,
    row: StrategyId,
    quoted_us: u64,
) {
    for run in 0..TAUGHT_RUNS {
        let factor = if run % 2 == 0 { 0.4 } else { 1.6 };
        arbitrator
            .cost_book_mut()
            .observe_report(&run_quoting(name, row, quoted_us, factor));
    }
}

/// **An uncertain row is planned with caution.**
///
/// `ash` offers its floor, 2 ms at 0.4, and an upgrade, 6 ms at 1.0, in a 9 ms
/// frame, both running about what they quote. A round plans a row above the
/// floor at (factor + z × spread) × quote, z the planner's for its risk (about
/// 1.645 at 5 %), and the floor at its factor alone.
/// - The upgrade's runs spread widely (0.4 then 1.6 times its quote): its
///   spread is over 0.4, so it is planned at about 2 × 6 = 12 ms and held
///   back — the envelope lent fits no upgrade on the agent's quotes.
/// - The same upgrade with steady runs has a narrow spread: planned at
///   about 1.1 × 6 ≈ 6.6 ms, it is taken.
/// - A floor of 8 ms whose runs spread as widely is planned at its factor,
///   about 8 ms: the round is not `Safety` — what the book does not know
///   never takes away the floor.
#[test]
fn an_uncertain_row_is_planned_with_caution() {
    let rows = vec![row(LowPower, 2_000, 0.4), row(HighPerformance, 6_000, 1.0)];
    let round = |arbitrator: &mut GornaArbitrator, rows: &[OfferRow]| {
        let (_, agent) = shared(Bidder::new("ash", rows.to_vec(), LowPower));
        Ask::of(9.0, Trigger::Refresh).run(arbitrator, &[agent])
    };
    let spread_of = |arbitrator: &GornaArbitrator, row: StrategyId| {
        (decided(arbitrator).corrections.iter())
            .find(|(agent, id, _)| *agent == ASH && *id == row)
            .map(|(_, _, correction)| correction.spread)
            .unwrap_or_else(|| panic!("{row:?} in {:?}", decided(arbitrator).corrections))
    };

    let mut uncertain = arbitrator();
    teach(&mut uncertain, "ash", LowPower, 2_000, 1.0);
    teach_widely_spread(&mut uncertain, "ash", HighPerformance, 6_000);
    let held = round(&mut uncertain, &rows);

    let caution = decided(&uncertain).planning.caution;
    assert!(
        (caution - z_of(PlanningConfig::default().risk)).abs() < 1e-12,
        "the round plans z of its risk: {caution}"
    );
    assert!(
        spread_of(&uncertain, HighPerformance) > 0.4,
        "runs of 0.4 and 1.6 times the quote spread widely: {:?}",
        decided(&uncertain).corrections
    );
    assert_eq!(
        chosen_on_quotes(&rows, &lent_to(&held, "ash")),
        LowPower,
        "the upgrade is held back while its spread is wide: {held:?}"
    );

    let mut steady = arbitrator();
    teach(&mut steady, "ash", LowPower, 2_000, 1.0);
    teach(&mut steady, "ash", HighPerformance, 6_000, 1.0);
    let taken = round(&mut steady, &rows);

    assert!(
        spread_of(&steady, HighPerformance) < 0.1,
        "sixty runs alike narrow it: {:?}",
        decided(&steady).corrections
    );
    assert_eq!(
        chosen_on_quotes(&rows, &lent_to(&taken, "ash")),
        HighPerformance,
        "the upgrade is taken once its runs are steady: {taken:?}"
    );

    let mut floor_only = arbitrator();
    teach_widely_spread(&mut floor_only, "ash", LowPower, 8_000);
    let floor = round(&mut floor_only, &[row(LowPower, 8_000, 0.4)]);
    assert!(
        spread_of(&floor_only, LowPower) > 0.4,
        "{:?}",
        decided(&floor_only).corrections
    );
    assert_ne!(
        floor.trigger,
        Trigger::Safety,
        "the floor is planned at its factor, not its caution: {floor:?}"
    );
}

/// **An envelope is lent in the agent's quoted units.**
///
/// `ash` offers 2 ms at 0.4, 4 ms at 0.7 and 7 ms at 1.0, and every run of each
/// took twice what it quoted. In a 12 ms frame, the round plans `Balanced`
/// (about 8.7 ms corrected; the best row, about 15 ms, does not fit), and lends
/// its envelope — decided in corrected time — divided by `Balanced`'s planned
/// factor: within the frame in real time, it fits `Balanced`'s 4 ms quote and
/// not the best row's 7 ms, so the agent, choosing on its own quotes, runs the
/// row planned.
#[test]
fn an_envelope_is_lent_in_the_agents_quoted_units() {
    let rows = vec![
        row(LowPower, 2_000, 0.4),
        row(Balanced, 4_000, 0.7),
        row(HighPerformance, 7_000, 1.0),
    ];
    let (_, agent) = shared(Bidder::new("ash", rows.clone(), LowPower));
    let mut arbitrator = arbitrator();
    for quoted in &rows {
        teach(
            &mut arbitrator,
            "ash",
            quoted.id,
            micros(quoted.cost.time.cpu),
            2.0,
        );
    }

    let allocation = Ask::of(12.0, Trigger::Refresh).run(&mut arbitrator, &[agent]);

    let caution = decided(&arbitrator).planning.caution;
    let corrections = decided(&arbitrator).corrections.to_vec();
    assert_eq!(corrections.len(), 3, "every row offered: {corrections:?}");
    let planned_factor = |row: StrategyId| {
        (corrections.iter())
            .find(|(agent, id, _)| *agent == ASH && *id == row)
            .map(|(_, _, correction)| correction.planned(caution))
            .unwrap_or_else(|| panic!("{row:?} in {corrections:?}"))
    };
    for quoted in &rows {
        assert!(
            planned_factor(quoted.id) >= 2.0,
            "{:?} runs twice its quote: {corrections:?}",
            quoted.id
        );
    }
    // The round as the DCC decides it, in corrected time.
    let corrected_rows: Vec<OfferRow> = (rows.iter())
        .map(|quoted| {
            let mut corrected = *quoted;
            corrected.cost.time.cpu = quoted.cost.time.cpu.mul_f64(planned_factor(quoted.id));
            corrected
        })
        .collect();
    let bids = [Bid {
        offer: Offer {
            agent: ASH,
            epoch: allocation.epoch,
            rows: corrected_rows,
            floor: LowPower,
            current: LowPower,
            health: 1.0,
        },
        importance: AgentImportance::Important,
        mode: AdaptationMode::Learning,
        hints: AgentHints::default(),
        kept: None,
        late: false,
    }];
    let decision = Arbiter::default().decide(&Round {
        epoch: allocation.epoch,
        trigger: Trigger::Refresh,
        target: decided(&arbitrator).target,
        memory: arbitrator.memory(),
        link_rate: PerLink::default(),
        waves: &[],
        background: &[],
        bids: &bids,
        planning: decided(&arbitrator).planning.clone(),
    });
    assert_eq!(decision.rows, vec![(ASH, Balanced)], "{:?}", decision.why);
    let in_real_time = lent_to(&decision.allocation, "ash").time.cpu;

    let lent = lent_to(&allocation, "ash");

    let expected = in_real_time.as_secs_f64() / planned_factor(Balanced);
    assert!(
        (lent.time.cpu.as_secs_f64() - expected).abs() <= 2e-6,
        "the corrected plan's {in_real_time:?} ÷ {}: {expected} s, lent {:?}",
        planned_factor(Balanced),
        lent.time.cpu
    );
    assert!(
        lent.time.cpu.as_secs_f64() * planned_factor(Balanced) <= 0.012 + 1e-6,
        "within the 12 ms frame in real time: {lent:?}"
    );
    assert_eq!(
        chosen_on_quotes(&rows, &lent),
        Balanced,
        "the agent runs the row planned: {lent:?}"
    );
}

/// **A row measured at no time is planned at a thousandth of its quote, however long it ran.**
///
/// `ash`'s only row quotes 1 ms and every run of it takes none, so its learnt
/// factor falls toward zero without end. In a 12 ms frame, the round lends
/// `ash` the same bounded envelope after a hundred runs, after a thousand, and
/// once the factor is too small for a number: at least its quote, and at most
/// a thousand frames.
#[test]
fn a_row_measured_at_no_time_is_planned_at_a_thousandth_of_its_quote() {
    let lent_after = |runs: usize| {
        let (_, agent) = shared(Bidder::new(
            "ash",
            vec![row(LowPower, 1_000, 1.0)],
            LowPower,
        ));
        let mut arbitrator = arbitrator();
        for _ in 0..runs {
            (arbitrator.cost_book_mut()).observe(ASH, LowPower, ms(1), Duration::ZERO);
        }
        let allocation = Ask::of(12.0, Trigger::Refresh).run(&mut arbitrator, &[agent]);
        lent_to(&allocation, "ash").time.cpu
    };

    let lent = lent_after(100);

    assert!(
        (ms(1)..=ms(12_000)).contains(&lent),
        "its quote at least, a thousand frames at most: {lent:?}"
    );
    assert_eq!(lent_after(1_000), lent, "after a thousand runs");
    assert_eq!(lent_after(20_000), lent, "after twenty thousand");
}

/// **A row is planned between a thousandth of its quote and a thousand times it.**
///
/// The upper bound grows with the caution for a row above the floor. A caution
/// under -1, which only a journal could hold, still plans the lower bound.
#[test]
fn a_planned_factor_stays_within_a_thousand_either_way() {
    let of = |factor: f64, caution: f64| {
        let correction = Correction {
            factor,
            spread: 0.0,
            runs: 1,
        };
        planned_factor(Some(&correction), LowPower, Balanced, caution)
    };

    assert_eq!(of(0.0, 1.0), 1e-3, "measured at no time");
    assert_eq!(of(1e-21, 1.0), 1e-3);
    assert_eq!(of(0.5, 1.0), 0.5, "within the bounds, its own factor");
    assert_eq!(of(1e9, 0.0), 1e3);
    assert_eq!(of(1e9, 1.0), 2e3, "above the floor, by its caution");
    assert_eq!(of(1.0, -5.0), 1e-3, "a caution no round plans with");
    assert_eq!(of(f64::NAN, 1.0), 1.0, "no number at all: its quote");
}

/// **A `Safety` round lends the floor at its quote, whatever row is pinned.**
///
/// `ash`'s floor quotes 2 ms and runs as quoted; its `HighPerformance`, pinned
/// by the developer, runs twice its 3 ms quote. A round opened as `Safety`
/// lends every agent its floor: `ash`'s envelope is its floor's 2 ms, in its
/// quoted units — not the floor's corrected time divided by the pinned row's
/// correction, about 0.95 ms, under the floor it runs whatever is lent.
#[test]
fn a_safety_round_lends_the_floor_at_its_quote_whatever_row_is_pinned() {
    let rows = vec![row(LowPower, 2_000, 0.4), row(HighPerformance, 3_000, 1.0)];
    let (_, agent) = shared(Bidder::new("ash", rows.clone(), LowPower));
    let mut arbitrator = arbitrator();
    teach(&mut arbitrator, "ash", LowPower, 2_000, 1.0);
    teach(&mut arbitrator, "ash", HighPerformance, 3_000, 2.0);

    let allocation = Ask::of(16.0, Trigger::Safety)
        .under(under_mode("ash", AdaptationMode::Manual(HighPerformance)))
        .run(&mut arbitrator, &[agent]);

    assert_eq!(allocation.trigger, Trigger::Safety, "{allocation:?}");
    let lent = lent_to(&allocation, "ash");
    assert!(
        fits(&rows[0].cost, &lent),
        "the floor's 2 ms quote fits what is lent: {lent:?}"
    );
}

/// **The row planned fits the envelope lent for it when it fills the frame.**
///
/// `ash`'s rows run 1.25 times their quotes, learned without spread, and the
/// round plans at the factor alone: its `HighPerformance`, quoting 1999 µs, is
/// planned at 2498.75 µs in a 2498 µs frame (times are counted in whole
/// microseconds), and taken. The envelope lent for it, in `ash`'s quoted units,
/// still fits its 1999 µs quote, so `ash` runs the row planned.
#[test]
fn the_row_planned_fits_the_envelope_lent_for_it_when_it_fills_the_frame() {
    let rows = vec![row(LowPower, 1_000, 0.4), row(HighPerformance, 1_999, 1.0)];
    let learned = Correction {
        factor: 1.25,
        spread: 0.0,
        runs: 60,
    };
    let corrections = vec![(ASH, LowPower, learned), (ASH, HighPerformance, learned)];
    let offer = Offer {
        agent: ASH,
        epoch: Epoch(1),
        rows: rows.clone(),
        floor: LowPower,
        current: LowPower,
        health: 1.0,
    };
    let mut bids = vec![Bid {
        offer: offer.clone(),
        importance: AgentImportance::Important,
        mode: AdaptationMode::Learning,
        hints: AgentHints::default(),
        kept: None,
        late: false,
    }];
    // What the kept agents hold, in their quoted units, before the bids are
    // corrected: none here.
    let held: Vec<(AgentId, Envelope)> = (bids.iter())
        .filter_map(|bid| bid.kept.map(|envelope| (bid.offer.agent, envelope)))
        .collect();
    for bid in &mut bids {
        crate::gorna::cost_book::correct_bid(bid, &corrections, 0.0);
    }
    let mut decision = Arbiter::default().decide(&Round {
        epoch: Epoch(1),
        trigger: Trigger::Refresh,
        target: us(2_498),
        memory: PerDevice::default(),
        link_rate: PerLink::default(),
        waves: &[],
        background: &[],
        bids: &bids,
        planning: Planning::default(),
    });
    assert_eq!(
        decision.rows,
        vec![(ASH, HighPerformance)],
        "{:?}",
        decision.why
    );

    crate::gorna::in_quotes::lend_in_quotes(
        &mut decision.allocation,
        &crate::gorna::in_quotes::Lending {
            quoted: &[offer],
            bids: &bids,
            planned: &decision.rows,
            kept: &decision.kept,
            held: &held,
            corrections: &corrections,
            caution: 0.0,
        },
    );

    let lent = lent_to(&decision.allocation, "ash");
    assert_eq!(
        chosen_on_quotes(&rows, &lent),
        HighPerformance,
        "the row planned fits what is lent: {lent:?}"
    );
}

/// **A bad first measure does not hold a row back for ever.**
///
/// `ash` offers its floor, 0.1 ms at 0.4, and `Balanced`, 0.4 ms at 0.9, in a
/// 16 ms frame. `Balanced` ran once at 300 times its quote — a cold start —,
/// then only the floor runs, at 20 times its quote:
/// - sixty runs on, `Balanced` is still planned far over 100 × 0.4 ms, over
///   the frame: the round plans the floor;
/// - six hundred runs on, its estimate has relaxed toward the floor's 20:
///   at about 0.4 ms × 29 it fits, and the round plans it — the agent,
///   choosing on its quotes, runs it, and can learn it again.
#[test]
fn a_bad_first_measure_does_not_hold_a_row_back_for_ever() {
    let rows = vec![row(LowPower, 100, 0.4), row(Balanced, 400, 0.9)];
    let round = |arbitrator: &mut GornaArbitrator| {
        let (_, agent) = shared(Bidder::new("ash", rows.clone(), LowPower));
        Ask::of(16.0, Trigger::Refresh).run(arbitrator, &[agent])
    };
    let mut arbitrator = arbitrator();
    (arbitrator.cost_book_mut()).observe_report(&run_quoting("ash", Balanced, 400, 300.0));
    teach(&mut arbitrator, "ash", LowPower, 100, 20.0);

    let first = round(&mut arbitrator);
    assert_eq!(
        chosen_on_quotes(&rows, &lent_to(&first, "ash")),
        LowPower,
        "`Balanced` still reads far above ×20: {:?}",
        decided(&arbitrator).corrections
    );

    for _ in 0..9 {
        teach(&mut arbitrator, "ash", LowPower, 100, 20.0);
    }
    let later = round(&mut arbitrator);
    assert_eq!(
        chosen_on_quotes(&rows, &lent_to(&later, "ash")),
        Balanced,
        "`Balanced` relaxed toward the floor's ×20: {:?}",
        decided(&arbitrator).corrections
    );
}

/// `time` in whole microseconds.
fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// **A `Stable` agent keeps its envelope as it holds it, under any
/// correction.**
///
/// `ash`'s rows run 0.77 times their quotes (a lane quoting above what it
/// takes). The first round lends `ash` an envelope in its quoted units;
/// `Stable` from then on, the second round keeps it — every nanosecond of it,
/// though the round plans it in measured time and lends it back in quoted time.
#[test]
fn a_stable_agent_keeps_its_envelope_as_it_holds_it_under_a_correction() {
    let rows = vec![row(LowPower, 3_333, 0.4), row(HighPerformance, 9_999, 1.0)];
    let (_, agent) = shared(Bidder::new("ash", rows, LowPower));
    let mut arbitrator = arbitrator();
    teach(&mut arbitrator, "ash", LowPower, 3_333, 0.77);
    teach(&mut arbitrator, "ash", HighPerformance, 9_999, 0.77);
    let agents = [agent];

    let first = Ask::of(16.0, Trigger::Refresh).run(&mut arbitrator, &agents);
    let held = lent_to(&first, "ash");
    let second = Ask::of(16.0, Trigger::Refresh)
        .under(under_mode("ash", AdaptationMode::Stable))
        .run(&mut arbitrator, &agents);
    let kept = lent_to(&second, "ash");

    assert_eq!(kept, held, "the envelope it held, kept");
}

// ── What the book exports, and what a profile seeds ───────────────

/// The row a book's `export` names for `agent`'s `row`, if it names one.
fn exported(
    rows: &[khora_core::agent::gorna::ProfileRow],
    agent: &str,
    row: StrategyId,
) -> Option<khora_core::agent::gorna::ProfileRow> {
    (rows.iter())
        .find(|exported| exported.agent == agent && exported.row == row)
        .cloned()
}

/// **The book exports what it learnt.**
///
/// `ash`'s `Balanced` learnt at 300 over ten runs, then its floor at 20 over
/// 120: `elm`'s floor at 3 over 30. The export names every learnt row once, by
/// its agent's name:
/// - each row's own factor and spread, as it learnt them: `Balanced`, unrun
///   while the floor ran, reads about 160 as a round plans it (relaxed toward
///   the floor), but is exported at its own 300;
/// - each row's runs, all of them: 10, 120, 30;
/// - a row never run is not exported, and a book that learnt nothing exports
///   nothing;
/// - the arbitrator's book exports the same.
#[test]
fn the_book_exports_what_it_learnt() {
    assert!(book().export().is_empty(), "a book that learnt nothing");
    let mut arbitrator = arbitrator();
    let book = arbitrator.cost_book_mut();
    let mut state = SEED;
    run(book, ASH, Balanced, 300.0, 0.0, 10, &mut state);
    run(book, ASH, LowPower, 20.0, 0.0, 120, &mut state);
    run(book, ELM, LowPower, 3.0, 0.0, 30, &mut state);
    assert!(
        (book.correction(ASH, Balanced).factor - 160.0).abs() < 1.0,
        "planned relaxed toward the floor: {:?}",
        book.correction(ASH, Balanced)
    );

    let rows = arbitrator.cost_book().export();

    assert_eq!(rows.len(), 3, "every learnt row, once: {rows:?}");
    let balanced = exported(&rows, "ash", Balanced).expect("`ash`'s `Balanced`");
    assert!(
        (balanced.factor - 300.0).abs() < 1e-3,
        "its own factor, not relaxed: {balanced:?}"
    );
    assert_eq!(balanced.runs, 10, "{balanced:?}");
    let floor = exported(&rows, "ash", LowPower).expect("`ash`'s floor");
    let planned = arbitrator.cost_book().correction(ASH, LowPower);
    assert!((floor.factor - 20.0).abs() < 1e-3, "{floor:?}");
    assert!(
        (floor.spread - planned.spread).abs() < 1e-12,
        "its spread as it learnt it: {floor:?}, {planned:?}"
    );
    assert_eq!(floor.runs, 120, "{floor:?}");
    let elm = exported(&rows, "elm", LowPower).expect("`elm`'s floor");
    assert!((elm.factor - 3.0).abs() < 1e-3, "{elm:?}");
    assert_eq!(elm.runs, 30, "{elm:?}");
    assert_eq!(
        exported(&rows, "ash", HighPerformance),
        None,
        "a row never run is not exported"
    );
}

/// One run of `agent`'s `row` into `book`, quoting 1 ms on the host and
/// taking `factor` times that.
fn steady_run(book: &mut CostBook, agent: AgentId, row: StrategyId, factor: f64) {
    book.observe(agent, row, ms(1), Duration::from_secs_f64(factor / 1_000.0));
}

/// Returns whether `spread`, a row's right after it was seeded, is the
/// `seeded` spread.
///
/// At least it, and at most it with the default prior's spread weighed down
/// by twenty runs seen.
fn within_the_prior(spread: f64, seeded: f64) -> bool {
    let prior = CostBookConfig::default().prior_spread;
    let most = (seeded * seeded + prior * prior / 21.0).sqrt();
    spread >= seeded - 1e-9 && spread <= most + 1e-9
}

/// **A profile seeds the book as a prior that measures overtake.**
///
/// A profile learnt `ash`'s `Balanced` at 3, spread 0.3, over fifty runs; this
/// machine runs it at its quote.
/// - Seeded, before any run, `Balanced` is planned at 3 and its spread is
///   the profile's 0.3 (the prior's own spread, weighed down by the twenty
///   runs the profile counts as seen, may add to it); `elm`, which the
///   profile does not name, is planned at its quotes.
/// - A row naming an agent not registered (`oak`) is ignored: nothing is
///   learnt of it, and the book exports no row of it.
/// - The profile weighs as at most twenty runs: one run at the quote leaves
///   the row above 2.8; a row learnt over three runs, seeded the same way,
///   falls under 2.6 from that one run; one learnt over fifty weighs as one
///   learnt over twenty.
/// - Eighty runs at the quote — about a second of frames — bring it within
///   0.1 of 1: this machine's measures have taken over.
/// - A book seeded from another's export plans at its factors, at its
///   spreads.
#[test]
fn a_profile_seeds_the_book_as_a_prior_that_measures_overtake() {
    use khora_core::agent::gorna::ProfileRow;
    let learnt = |agent: &str, runs: u32| ProfileRow {
        agent: agent.to_owned(),
        row: Balanced,
        factor: 3.0,
        spread: 0.3,
        runs,
    };
    let seeded = |runs: u32| {
        let mut book = book();
        book.seed(&[learnt("ash", runs), learnt("oak", runs)], &[ASH, ELM]);
        book
    };

    let mut book = seeded(50);

    let before = book.correction(ASH, Balanced);
    assert!((before.factor - 3.0).abs() < 1e-12, "seeded: {before:?}");
    assert!(
        within_the_prior(before.spread, 0.3),
        "seeded at its spread: {before:?}"
    );
    assert_eq!(
        book.correction(ELM, Balanced),
        Correction::default(),
        "an agent the profile does not name plans at its quotes"
    );
    let rows = book.export();
    assert!(
        rows.iter().all(|row| row.agent == "ash"),
        "no row of an agent not registered: {rows:?}"
    );
    assert!(exported(&rows, "ash", Balanced).is_some(), "{rows:?}");

    steady_run(&mut book, ASH, Balanced, 1.0);
    let once = book.correction(ASH, Balanced);
    assert!(
        once.factor > 2.8,
        "one run does not undo twenty runs' prior: {once:?}"
    );
    let mut few = seeded(3);
    steady_run(&mut few, ASH, Balanced, 1.0);
    assert!(
        few.correction(ASH, Balanced).factor < 2.6,
        "a prior of three runs gives way sooner: {:?}",
        few.correction(ASH, Balanced)
    );
    let mut capped = seeded(20);
    steady_run(&mut capped, ASH, Balanced, 1.0);
    assert!(
        (capped.correction(ASH, Balanced).factor - once.factor).abs() < 1e-12,
        "fifty runs weigh as twenty: {:?}, {once:?}",
        capped.correction(ASH, Balanced)
    );

    for _ in 1..80 {
        steady_run(&mut book, ASH, Balanced, 1.0);
    }
    let overtaken = book.correction(ASH, Balanced);
    assert!(
        (overtaken.factor - 1.0).abs() < 0.1,
        "eighty runs at the quote: {overtaken:?}"
    );

    let mut state = SEED;
    let mut taught = self::book();
    run(&mut taught, ASH, LowPower, 2.0, 0.05, 60, &mut state);
    run(&mut taught, ELM, Balanced, 0.5, 0.05, 60, &mut state);
    let mut copy = self::book();
    copy.seed(&taught.export(), &[ASH, ELM]);
    for (agent, row) in [(ASH, LowPower), (ELM, Balanced)] {
        let (from, to) = (taught.correction(agent, row), copy.correction(agent, row));
        assert!(
            (from.factor - to.factor).abs() < 1e-12 && within_the_prior(to.spread, from.spread),
            "{agent}'s {row:?}: {from:?} seeded as {to:?}"
        );
    }
}

/// **A row never run keeps its spread from one profile to the next.**
///
/// `ash`'s `Balanced` learnt at 2 over sixty runs, within ±5 %, is exported. A
/// run that never runs that row seeds its book from the profile and exports it
/// again; fifty such runs in a row — fifty boots in which the agent kept to
/// another row — still export it at the spread first learnt, within 0.01: a
/// profile carried from run to run adds no uncertainty of its own to a row
/// nothing measured.
#[test]
fn a_row_never_run_keeps_its_spread_from_one_profile_to_the_next() {
    let mut state = SEED;
    let mut taught = book();
    run(&mut taught, ASH, Balanced, 2.0, 0.05, 60, &mut state);
    let mut rows = taught.export();
    let first = exported(&rows, "ash", Balanced).expect("`ash`'s `Balanced`");

    for _ in 0..50 {
        let mut next = book();
        next.seed(&rows, &[ASH]);
        rows = next.export();
    }

    let last = exported(&rows, "ash", Balanced).expect("`ash`'s `Balanced`");
    assert!(
        (last.factor - first.factor).abs() < 1e-12,
        "{first:?} then {last:?}"
    );
    assert!(
        (last.spread - first.spread).abs() < 0.01,
        "fifty runs that never ran it: {first:?} exported as {last:?}"
    );
}

/// **A seeded spread, however large, plans a bounded time.**
///
/// A profile is a file anyone can edit; its rows, made sane, hold a finite
/// spread of at least 0 but no bound above. Seeded with them, a round plans a
/// row above the floor:
/// - `elm`'s `HighPerformance`, learnt at 2 with a spread of 10²⁰⁰, is
///   planned at no less than twice its 2 ms quote — never at its quote, as
///   if nothing were known of it;
/// - `ash`'s `HighPerformance`, learnt at 2 with a spread of 10²⁵, is
///   planned at a host time a `Duration` holds, without panicking the
///   DCC's thread.
#[test]
fn a_seeded_spread_however_large_plans_a_bounded_time() {
    use khora_core::agent::gorna::{CostProfile, ProfileRow};
    let edited = |agent: &str, spread: f64| ProfileRow {
        agent: agent.to_owned(),
        row: HighPerformance,
        factor: 2.0,
        spread,
        runs: 20,
    };
    let profile = CostProfile {
        rows: vec![edited("elm", 1e200), edited("ash", 1e25)],
        ..CostProfile::default()
    };
    let mut book = book();
    book.seed(&profile.sane_rows(), &[ASH, ELM]);
    let caution = z_of(PlanningConfig::default().risk);
    let rows = || vec![row(LowPower, 1_000, 0.4), row(HighPerformance, 2_000, 1.0)];
    let planned_top = |offer: &Offer| {
        (offer.rows.iter())
            .find(|row| row.id == HighPerformance)
            .map(|row| row.cost.time.cpu)
            .expect("the top row")
    };

    let mut elm = offer("elm", rows(), LowPower);
    let corrections = book.corrections(std::slice::from_ref(&elm));
    crate::gorna::cost_book::correct(&mut elm, &corrections, caution);
    assert!(
        planned_top(&elm) >= us(4_000),
        "a spread of 1e200 planned at {:?}: {corrections:?}",
        planned_top(&elm)
    );

    let mut ash = offer("ash", rows(), LowPower);
    let corrections = book.corrections(std::slice::from_ref(&ash));
    let planned = std::panic::catch_unwind(move || {
        crate::gorna::cost_book::correct(&mut ash, &corrections, caution);
        planned_top(&ash)
    });
    assert!(planned.is_ok(), "a spread of 1e25 panics the round");
}
