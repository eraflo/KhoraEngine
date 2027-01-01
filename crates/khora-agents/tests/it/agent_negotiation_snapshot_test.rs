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

//! What every agent offers GORNA, pinned: the rows, in order, with the
//! graphics memory each quotes, for a request before any frame.
//!
//! Reorganising where lanes live must not change what the arbiter is offered:
//! each family offers one row per level of its lanes, so a lane that goes
//! missing drops a strategy here. Timings are left out: they come from cost
//! estimators, which are free to evolve.
//!
//! Nothing here needs a GPU: an offer is answered with nothing measured.

use khora_core::agent::gorna::StrategyId::{self, Balanced, HighPerformance, LowPower};
use khora_core::agent::Agent;
use khora_core::lane::level::Impact;

use crate::families::shadows::fixtures::LEVEL_MEMORY;
use crate::families::{agent_of, agent_on, registration_of, EVERY_CAP};
use crate::protocol::request;

const MIB: u64 = 1024 * 1024;

/// The rows an agent offers, each with the graphics memory it quotes.
type Rows = &'static [(StrategyId, u64)];

/// The levels of a family's lanes, each with its name and what it gives up.
type Levels = &'static [(&'static str, StrategyId, Impact)];

/// **Each agent offers one row per level of its lanes**, cheapest first, and
/// reports, as itself, the row it starts on: its family's default level, else
/// the cheapest.
#[test]
fn each_agent_offers_one_row_per_level_of_its_lanes() {
    let table: [(&str, StrategyId, Rows); 11] = [
        // One row per voice level.
        (
            "audio",
            LowPower,
            &[(LowPower, 0), (Balanced, 0), (HighPerformance, 0)],
        ),
        // Its step is a game setting: GORNA has no step to choose.
        ("physics", Balanced, &[(Balanced, 0)]),
        // The critical level, then the whole one.
        ("script", Balanced, &[(LowPower, 0), (Balanced, 0)]),
        // Atlases of 5.5, 22 and 88 MiB.
        (
            "shadows",
            LowPower,
            &[
                (LowPower, LEVEL_MEMORY[0]),
                (Balanced, LEVEL_MEMORY[1]),
                (HighPerformance, LEVEL_MEMORY[2]),
            ],
        ),
        // The unlit lane, the forward lane, and Forward+ with its 8 MiB of
        // light lists.
        (
            "renderer",
            Balanced,
            &[
                (LowPower, 0),
                (Balanced, 4096),
                (HighPerformance, 4096 + 8 * MIB),
            ],
        ),
        // The uniform block.
        ("skybox", Balanced, &[(Balanced, 80)]),
        // The camera block.
        ("grid", Balanced, &[(Balanced, 80)]),
        // The camera and style blocks, and the model ring's first chunk in
        // each of the 2 frames in flight, 1000 blocks of 256 bytes: a level
        // quotes its whole first build before it runs.
        (
            "wireframe",
            Balanced,
            &[(Balanced, 80 + 32 + 2 * 1000 * 256)],
        ),
        // The camera block and the storage of 4096 lines.
        ("gizmo", Balanced, &[(Balanced, 80 + 4096 * 48)]),
        // The projection block and the storages of 1024 nodes and 1024 glyphs.
        ("ui", Balanced, &[(Balanced, 64 + 1024 * 64 + 1024 * 64)]),
        // Rush, then paced: rush until a quote exists.
        (
            "loading",
            HighPerformance,
            &[(HighPerformance, 0), (Balanced, 0)],
        ),
    ];

    for (id, starts_on, rows) in table {
        // Forward+ alone asks for more than a device must do.
        let mut agent = match id {
            "renderer" => agent_on(id, &EVERY_CAP),
            _ => agent_of(id),
        };
        let report = agent.report();
        assert_eq!(report.agent, registration_of(id).agent, "{id}");
        assert_eq!(report.row, starts_on, "{id}: the row it starts on");

        let offer = agent.offer(&request());
        assert_eq!(offer.agent, registration_of(id).agent, "{id}");
        assert_eq!(offer.current, starts_on, "{id}");
        let offered: Vec<_> = (offer.rows.iter())
            .map(|row| (row.id, row.cost.memory.gpu))
            .collect();
        assert_eq!(offered, rows, "{id}: its rows");
    }
}

/// **Each level says what it costs the picture or the game.** An exact family
/// offers only levels that keep the result: no budget may buy a cheaper
/// simulation that lands bodies elsewhere, and a cut of the scripts defers a
/// turn without changing what a turn computes. The unlit lane is a difference
/// a player sees, no light at all; the forward lane and Forward+ draw the
/// reference image — the forward lane only quotes worse on a frame past its
/// light caps.
#[test]
fn each_level_has_the_impact_of_what_it_gives_up() {
    let table: [(&str, Levels); 3] = [
        ("physics", &[("standard", Balanced, Impact::None)]),
        (
            "script",
            &[
                ("critical", LowPower, Impact::None),
                ("whole", Balanced, Impact::None),
            ],
        ),
        (
            "renderer",
            &[
                ("unlit", LowPower, Impact::Major),
                ("lit forward", Balanced, Impact::None),
                ("forward+", HighPerformance, Impact::None),
            ],
        ),
    ];
    for (id, levels) in table {
        let lanes: Vec<_> = registration_of(id).lanes.iter().map(|m| m()).collect();
        let found: Vec<_> = (lanes.iter())
            .flat_map(|lane| lane.levels())
            .map(|level| (level.name, level.id, level.impact))
            .collect();
        assert_eq!(found, levels, "{id}");
    }
}
