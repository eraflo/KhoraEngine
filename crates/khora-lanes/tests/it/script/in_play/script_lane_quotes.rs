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

//! **The script family is priced on its measured demand.** Its lane quotes
//! two levels: the critical one, `LowPower`, at the lane's overhead and what
//! its `[Critical]` behaviors need, and the whole one, `Balanced`, at the
//! overhead and what every due instance needs — each turned into time at the
//! measured rate. A level's share says how many turns it serves on time — the
//! critical one the critical share of the due instances, the whole one all of
//! them — never what they compute, which the cuts leave exact.

use std::time::Duration;

use khora_core::agent::gorna::StrategyId;
use khora_data::ecs::{Transform, World};

use super::behavior_session::{attach, Project, Session};
use crate::script::script_lane_run::price_of;

/// The frame played: 1/60 s.
const TARGET: Duration = Duration::from_micros(16_667);

/// `Vital`, critical, and `Plain`, each turn a loop.
const CREW: Project = &[(
    "game/crew.erg",
    "[Critical]
     behavior Vital { int n = 0; void Update(float dt) { int i = 0; while (i < 100) { i += 1; } n += 1; } }
     behavior Plain { int n = 0; void Update(float dt) { int i = 0; while (i < 300) { i += 1; } n += 1; } }",
)];

/// A session of `vital` `Vital`s and `plain` `Plain`s, three frames played.
fn crew(vital: usize, plain: usize) -> Session {
    let mut session = Session::new(World::new(), CREW);
    for (behavior, count) in [("Vital", vital), ("Plain", plain)] {
        for _ in 0..count {
            let entity = session.world.spawn(Transform::identity());
            attach(&mut session.world, entity, behavior, &[]);
        }
    }
    for _ in 0..3 {
        session.frame(TARGET.as_secs_f32());
    }
    session
}

/// The time `fuel` takes at `rate` instructions per millisecond.
fn at_rate(fuel: u64, rate: f64) -> Duration {
    Duration::from_secs_f64(fuel as f64 / rate / 1_000.0)
}

/// Whether `actual` is `expected` within a microsecond.
fn about(actual: Duration, expected: Duration) -> bool {
    actual.abs_diff(expected) <= Duration::from_micros(1)
}

/// **Two levels on the measured demand: the critical one and the whole
/// one.** One `Vital` and three `Plain`s: the critical level is priced at the
/// overhead and the critical demand and serves one turn in four — the share
/// of the due instances that are critical; the whole level at the overhead
/// and the whole demand, and serves them all.
#[test]
fn the_script_lane_quotes_a_critical_level_and_a_whole_one_on_the_measured_demand() {
    let mut session = crew(1, 3);
    let quotes = session.quote();
    let scripts = &session.scripts;
    let (overhead, rate) = (scripts.overhead(), scripts.rate());
    let demand = scripts.demand(TARGET.as_secs_f32());
    assert_eq!(
        scripts.last_report().rows.swept,
        0,
        "set-up: no system swept"
    );
    assert!(
        overhead > Duration::ZERO,
        "set-up: the lane measured its overhead"
    );
    assert!(
        demand.critical > 0 && demand.critical < demand.all,
        "set-up: {demand:?}"
    );

    let ids: Vec<StrategyId> = quotes.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        [StrategyId::LowPower, StrategyId::Balanced],
        "{quotes:?}"
    );
    let critical = price_of(&quotes, StrategyId::LowPower);
    let whole = price_of(&quotes, StrategyId::Balanced);
    let floor = overhead + at_rate(demand.critical, rate);
    let all = overhead + at_rate(demand.all, rate);
    assert!(
        about(critical.time.cpu, floor),
        "the critical level is the overhead and the critical demand: {:?} vs {floor:?}",
        critical.time.cpu
    );
    assert!(
        about(whole.time.cpu, all),
        "the whole level is the overhead and the whole demand: {:?} vs {all:?}",
        whole.time.cpu
    );
    assert!(
        whole.time.cpu > overhead,
        "the whole level is above the overhead"
    );
    assert_eq!(
        critical.served(),
        0.25,
        "one of four due instances is critical"
    );
    assert_eq!(whole.served(), 1.0, "every turn on time");
}

/// **With no critical behavior, the critical level serves no turn on
/// time.** Four `Plain`s: the critical level is the overhead alone, serving
/// nothing.
#[test]
fn with_no_critical_behavior_the_critical_level_is_the_overhead_serving_nothing() {
    let mut session = crew(0, 4);
    let quotes = session.quote();
    let overhead = session.scripts.overhead();

    let critical = price_of(&quotes, StrategyId::LowPower);
    assert!(
        about(critical.time.cpu, overhead),
        "nothing critical to price past the overhead: {:?} vs {overhead:?}",
        critical.time.cpu
    );
    assert_eq!(critical.served(), 0.0, "no due instance is critical");
}
