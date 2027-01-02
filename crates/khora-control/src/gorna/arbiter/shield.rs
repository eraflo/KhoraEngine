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

//! The shield: what every proposal must satisfy before the arbiter keeps it.

use khora_core::agent::gorna::protocol::BindingConstraint;
use khora_core::agent::gorna::{AgentId, StrategyId};

use super::super::decide::{breach, fits_envelope};
use super::problem::Problem;
use super::{planned, Proposal};

/// Why the shield refused a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The proposal breaks a constraint of the frame.
    Breach(BindingConstraint),
    /// The proposal plans a row the agent's policies rule out.
    RuledOut {
        /// The agent.
        agent: AgentId,
        /// The row planned for it.
        row: StrategyId,
    },
}

/// Checks a proposal against the problem.
pub(crate) struct Shield;

impl Shield {
    /// Accepts `proposal` for `problem`, or says why it may not be kept.
    ///
    /// Every planned row must be one the policies allow (or the base row), an
    /// agent holding a late or kept envelope stays on its base row, and the
    /// frame's time and memory fit on every device.
    ///
    /// # Errors
    ///
    /// Returns the first row ruled out, else the constraint the plan breaks.
    pub(crate) fn check(problem: &Problem<'_>, proposal: &Proposal) -> Result<(), Refusal> {
        for (agent, (bid, base)) in problem.bids.iter().zip(problem.base).enumerate() {
            let row = proposal.rows.get(agent).copied().flatten();
            if row.is_none() || row == base.row {
                continue;
            }
            let row = row.unwrap_or_default();
            let refused = || Refusal::RuledOut {
                agent: bid.offer.agent,
                row: bid
                    .offer
                    .rows
                    .get(row)
                    .map_or(bid.offer.floor, |row| row.id),
            };
            let Some(offered) = bid.offer.rows.get(row) else {
                return Err(refused());
            };
            let ruled_out = base.fixed.is_some()
                || base.out.get(row).copied().unwrap_or(true)
                || base
                    .ceiling
                    .is_some_and(|ceiling| !fits_envelope(&offered.cost, &ceiling));
            if ruled_out {
                return Err(refused());
            }
        }
        match breach(
            &problem.round,
            &problem.bids,
            &planned(problem.base, proposal),
        ) {
            Some(binding) => Err(Refusal::Breach(binding)),
            None => Ok(()),
        }
    }
}
