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

//! What a run takes of the work waiting, whichever lane runs it.
//!
//! The kinds of work are registrations ([`Work`](khora_core::lane::work::Work)),
//! done in their family's order; a unit is one of a kind's, priced by the kind.

use std::time::Duration;

use khora_core::lane::cost::{Cost, PerDevice};
use khora_core::lane::LaneReport;

use super::{LoadingInputs, LoadingOutputs};

/// The work waiting: each kind's units' costs, kinds in order.
pub(super) struct Waiting {
    kinds: Vec<Vec<Duration>>,
}

impl Waiting {
    /// Prices the units waiting in `inputs`.
    pub(super) fn of(inputs: &LoadingInputs<'_>) -> Self {
        Self {
            kinds: inputs.works.units(),
        }
    }

    /// Takes every unit.
    pub(super) fn all(&self) -> Vec<usize> {
        self.kinds.iter().map(Vec::len).collect()
    }

    /// Returns the units taken in turn while their cost stays within `budget`.
    ///
    /// The first unit is always taken; without a budget, every unit. The kinds
    /// go in their order. The first unit that does not fit stops the taking,
    /// so what is left keeps its order.
    pub(super) fn within(&self, budget: Option<Duration>) -> Vec<usize> {
        let Some(budget) = budget else {
            return self.all();
        };
        let mut taken = vec![0usize; self.kinds.len()];
        let mut spent = Duration::ZERO;
        'taking: for (kind, costs) in self.kinds.iter().enumerate() {
            for cost in costs {
                let first = taken.iter().all(|count| *count == 0);
                if !first && spent + *cost > budget {
                    break 'taking;
                }
                spent += *cost;
                taken[kind] += 1;
            }
        }
        taken
    }

    /// Returns what taking `taking` costs, and the share of the waiting work it is:
    /// no share when it is all of it.
    pub(super) fn cost(&self, taking: &[usize]) -> Cost {
        let total = self.time(&self.all());
        let time = self.time(taking);
        let share = (time < total).then(|| (time.as_secs_f64() / total.as_secs_f64()) as f32);
        Cost {
            time: PerDevice {
                cpu: time,
                ..PerDevice::default()
            },
            share,
            ..Cost::default()
        }
    }

    /// Returns the time `taking` costs.
    fn time(&self, taking: &[usize]) -> Duration {
        self.kinds
            .iter()
            .zip(taking)
            .map(|(costs, count)| costs[..(*count).min(costs.len())].iter().sum::<Duration>())
            .sum()
    }
}

/// Runs one unit's load, turning a panic into the message it carried.
pub(super) fn catch_unit<R>(unit: impl FnOnce() -> R) -> Result<R, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(unit)).map_err(|panic| {
        panic
            .downcast_ref::<&str>()
            .map(|why| (*why).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".to_owned())
    })
}

/// Loads the units `taking` names from the front of each kind.
///
/// Each result is staged under its lease. What it does not take stays in its
/// kind's inputs, in order, and goes back to its mailbox after the run.
pub(super) fn load(
    taking: &[usize],
    inputs: &mut LoadingInputs<'_>,
    out: &mut LoadingOutputs,
) -> LaneReport {
    inputs.works.run(taking, &mut out.works);
    LaneReport {
        done: 1.0,
        stalled: false,
        message: None,
    }
}
