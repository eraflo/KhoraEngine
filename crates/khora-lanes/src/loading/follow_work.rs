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

//! The follows of the live imprints: one unit per request, its stamps read off the frame.

use std::time::Duration;

use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_data::scene::{FollowRequest, PreparedFollow};
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;
use khora_core::util::panics::caught;

/// What one follow is priced at before any is measured: a stamp of a few
/// hundred entities, read twice and compared.
const FOLLOW_COST: Duration = Duration::from_millis(5);

/// The follows filed: each knows where its stamps are read from.
#[derive(LaneInputs)]
pub struct FollowInputs {
    /// The follows filed since the last run.
    #[take]
    pub follows: Vec<FollowRequest>,
}

/// One prepared follow per request, each under the lease of the world's
/// components and of the stamps held staying as it read them.
#[derive(LaneOutputs, Default)]
pub struct FollowOutputs {
    /// The follows prepared.
    #[staged]
    pub prepared: Leases<PreparedFollow>,
}

/// Preparing the follows filed, after the project's index their stamps are read through.
pub struct FollowWork;

impl Work for FollowWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "follows";
    const AFTER: &'static [&'static str] = &["scenes"];
    type Inputs<'f> = FollowInputs;
    type Outputs = FollowOutputs;

    fn units(inputs: &FollowInputs) -> Vec<Duration> {
        vec![FOLLOW_COST; inputs.follows.len()]
    }

    fn run(count: usize, inputs: &mut FollowInputs, outputs: &mut FollowOutputs) {
        let count = count.min(inputs.follows.len());
        let follows: Vec<_> = inputs.follows.drain(..count).collect();
        for request in follows {
            let again = request.clone();
            // A decoder that panics refuses the stamps, as one that does not read.
            let prepared = caught(|| request.prepare())
                .unwrap_or_else(|why| again.refuse(&format!("reading it panicked: {why}")));
            let lease = prepared.lease();
            outputs.prepared.push(vec![prepared], Some(lease));
        }
    }
}

khora_core::register_work!(FollowWork);

// Filed at a frame's boundary; held while the family is off, one at most.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<FollowRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
