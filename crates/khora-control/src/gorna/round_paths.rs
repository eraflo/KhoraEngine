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

//! How long a round's rows are measured to take, on the frame's critical path.

use std::time::Duration;

use khora_core::agent::gorna::protocol::Offer;
use khora_core::agent::gorna::{AgentId, Correction, StrategyId};
use khora_core::lane::cost::{Cost, PerDevice};

use super::admission::critical_paths;
use super::cost_book::correct;
use super::plan::Plan;
use super::round::{Bid, Round};
use super::units::each;

/// The critical paths of a round, on each device.
///
/// Every row counts for the time it is learnt to take. What a round adds to be
/// safe (the caution for a row's spread, its expected growth, the slack of an
/// envelope kept) is left out: a path with it is longer than any frame shows.
#[derive(Debug, Clone, Copy)]
pub(super) struct RoundPaths {
    /// With the rows planned at the least target asked, if one was.
    pub(super) least: Option<PerDevice<Duration>>,
    /// With the rows the agents run under the round.
    pub(super) planned: PerDevice<Duration>,
}

/// Returns the path of the rows the agents run in `round`, `planned` for each.
///
/// The `offers` are the agents' own, taken at their `corrections`. An agent
/// with an offer and no row planned keeps its envelope, so it runs the row it
/// runs now. One that offered nothing runs a row nobody knows: it costs what
/// `silent` says.
pub(super) fn path_of(
    round: &Round<'_>,
    offers: &[Offer],
    corrections: &[(AgentId, StrategyId, Correction)],
    planned: &[(AgentId, StrategyId)],
    silent: impl Fn(&Bid) -> Cost,
) -> PerDevice<Duration> {
    let bids: Vec<Bid> = (round.bids.iter())
        .map(|bid| {
            let mut bid = bid.clone();
            if let Some(quoted) = offers.iter().find(|o| o.agent == bid.offer.agent) {
                bid.offer = quoted.clone();
                correct(&mut bid.offer, corrections, 0.0);
            }
            bid
        })
        .collect();
    paths(round, &bids, |bid| {
        if bid.offer.rows.is_empty() {
            return silent(bid);
        }
        let row = (planned.iter())
            .find(|(agent, _)| *agent == bid.offer.agent)
            .map_or(bid.offer.current, |(_, row)| *row);
        (bid.offer.rows.iter())
            .find(|offered| offered.id == row)
            .map(|offered| offered.cost)
            .unwrap_or_default()
    })
}

/// Returns what the envelope `bid` keeps lends, as a cost; none without one.
pub(super) fn kept_cost(bid: &Bid) -> Cost {
    Cost {
        time: bid.kept.map(|kept| kept.time).unwrap_or_default(),
        ..Cost::default()
    }
}

/// Returns the critical path of `round`'s frame on each device, each of `bids` costing what `cost` says.
fn paths(round: &Round<'_>, bids: &[Bid], cost: impl Fn(&Bid) -> Cost) -> PerDevice<Duration> {
    let plans: Vec<Plan> = bids.iter().map(|bid| Plan::at(cost(bid))).collect();
    let bids: Vec<&Bid> = bids.iter().collect();
    each(&critical_paths(round, &bids, &plans), Duration::from_micros)
}
