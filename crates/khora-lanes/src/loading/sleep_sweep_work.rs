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

//! The searches for the ids of the zones left that no one names: one unit per search.

use std::time::Duration;

use khora_core::lane::work::Work;
use khora_data::scene::SleepSweep;
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;

/// What an entity costs a search, about: the values that can name another, read.
const ENTITY_COST: Duration = Duration::from_micros(1);

/// The searches for the ids no one names.
#[derive(LaneInputs)]
pub struct SleepSweepInputs {
    /// The searches filed since the last run.
    #[take]
    pub sweeps: Vec<SleepSweep>,
}

/// Nothing: a search holds what it found.
#[derive(LaneOutputs, Default)]
pub struct SleepSweepOutputs {}

/// Searching for the ids of the zones left that no one names, once nothing else waits.
pub struct SleepSweepWork;

impl Work for SleepSweepWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "sleep sweeps";
    const AFTER: &'static [&'static str] = &["gpu copies"];
    type Inputs<'f> = SleepSweepInputs;
    type Outputs = SleepSweepOutputs;

    fn units(inputs: &SleepSweepInputs) -> Vec<Duration> {
        let cost = |sweep: &SleepSweep| ENTITY_COST * sweep.entities() as u32;
        inputs.sweeps.iter().map(cost).collect()
    }

    fn run(count: usize, inputs: &mut SleepSweepInputs, _outputs: &mut SleepSweepOutputs) {
        let count = count.min(inputs.sweeps.len());
        for sweep in inputs.sweeps.drain(..count) {
            sweep.run();
        }
    }
}

khora_core::register_work!(SleepSweepWork);

// Filed as too many sleep; held while the family is off: whoever filed it waits for it.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<SleepSweep>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
