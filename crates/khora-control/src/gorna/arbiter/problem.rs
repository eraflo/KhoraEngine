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

//! The problem a round plans beyond its own frame, which every proposer and
//! the shield plan and check.
//!
//! See the book: concepts/arbiter.md, "Formalisation".

use std::time::Duration;

use khora_core::lane::cost::Device;

use super::super::decide::{critical_paths, weight, Bid, Plan, Round};

/// The problem a round plans, built once for its proposers and its shield.
///
/// Its rows above the floor, other than the base row, are grown by the agent's
/// expected growth. Its target is the round's less the margin, never less than
/// the base plans take on the critical path: growth and margin weigh the
/// upgrades, never refuse what admission let in.
pub(crate) struct Problem<'p> {
    /// The round as it is planned: its bids grown, its target less the margin.
    pub(crate) round: Round<'p>,
    /// The bids of `round`, by reference, in agent order.
    pub(crate) bids: Vec<&'p Bid>,
    /// What admission planned for each bid, in the same order.
    pub(crate) base: &'p [Plan],
}

impl<'p> Problem<'p> {
    /// Returns the problem `round` plans over `grown`, its bids as [`grown`] returns
    /// them for the plans `base`.
    pub(crate) fn of(round: &Round<'p>, grown: &'p [Bid], base: &'p [Plan]) -> Self {
        let bids: Vec<&Bid> = grown.iter().collect();
        let paths = critical_paths(round, &bids, base);
        let base_path = Device::ALL
            .into_iter()
            .map(|device| device.get(&paths))
            .max()
            .unwrap_or_default();
        let target = round
            .target
            .saturating_sub(round.planning.margin)
            .max(Duration::from_micros(base_path));
        Self {
            round: Round {
                target,
                bids: grown,
                ..round.clone()
            },
            bids,
            base,
        }
    }
}

/// Returns `bids`, admitted at the plans `base`, as the horizon of `round` expects them.
pub(crate) fn grown(round: &Round<'_>, bids: &[&Bid], base: &[Plan]) -> Vec<Bid> {
    (bids.iter().zip(base))
        .map(|(bid, plan)| grown_bid(round, bid, plan.row))
        .collect()
}

/// Returns `bid` with each row above its floor, but its base row `base`,
/// grown by its agent's expected growth when that growth is above 1.
fn grown_bid(round: &Round<'_>, bid: &Bid, base: Option<usize>) -> Bid {
    let mut bid = bid.clone();
    let growth = round.planning.growth_of(bid.offer.agent);
    if !growth.is_finite() || growth <= 1.0 {
        return bid;
    }
    let floor = bid.offer.floor;
    let scale = |time: Duration| Duration::from_secs_f64(time.as_secs_f64() * growth);
    for (_, row) in (bid.offer.rows.iter_mut().enumerate())
        .filter(|(index, row)| row.id != floor && Some(*index) != base)
    {
        let time = &mut row.cost.time;
        time.cpu = scale(time.cpu);
        time.gpu = scale(time.gpu);
        time.npu = scale(time.npu);
        time.other = scale(time.other);
    }
    bid
}

/// Returns what switching `bid`'s agent to `row` charges, in weighed quality.
///
/// Its weight times the switch's preparation and transient, over the
/// horizon. The running row, a row the planning names no preparation for,
/// and a round with no horizon charge nothing.
pub(crate) fn charge(round: &Round<'_>, bid: &Bid, row: usize) -> f64 {
    let planning = &round.planning;
    let Some(offered) = bid.offer.rows.get(row) else {
        return 0.0;
    };
    if planning.horizon.is_zero() || offered.id == bid.offer.current {
        return 0.0;
    }
    match planning.switch_of(bid.offer.agent, offered.id) {
        Some(prepare) => {
            weight(bid) * (prepare + planning.transient).as_secs_f64()
                / planning.horizon.as_secs_f64()
        }
        None => 0.0,
    }
}

/// Returns what planning `row` for `bid` is worth: its weighed quality, less
/// what switching to it charges. Nothing planned is worth nothing.
pub(crate) fn value_of(round: &Round<'_>, bid: &Bid, row: Option<usize>) -> f64 {
    row.map_or(0.0, |row| {
        weight(bid) * f64::from(bid.offer.rows[row].quality) - charge(round, bid, row)
    })
}

/// Returns what `plans` are worth for `bids`: each one's planned row's value.
pub(crate) fn value(round: &Round<'_>, bids: &[&Bid], plans: &[Plan]) -> f64 {
    bids.iter()
        .zip(plans)
        .map(|(bid, plan)| value_of(round, bid, plan.row))
        .sum()
}
