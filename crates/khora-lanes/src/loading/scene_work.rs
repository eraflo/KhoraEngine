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

//! The scene loads: one unit per load, prepared off the frame.

use std::sync::Arc;
use std::time::Duration;

use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_data::scene::loading::{PreparedLoad, SceneLoadRequest, SceneLoading};
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;

/// What one scene load is priced at before any is measured: a scene of a few
/// thousand entities, read and staged.
const SCENE_COST: Duration = Duration::from_millis(20);

/// The scene loads filed, and who prepares them.
#[derive(LaneInputs)]
pub struct SceneInputs<'f> {
    /// The scene loads filed since the last run.
    #[take]
    pub scenes: Vec<SceneLoadRequest>,
    /// Who prepares the scene loads.
    #[resource]
    pub loading: &'f Arc<dyn SceneLoading>,
}

/// One prepared load per scene, each under the lease of the world's
/// components staying as they were when it was prepared.
#[derive(LaneOutputs, Default)]
pub struct SceneOutputs {
    /// The loads prepared.
    #[staged]
    pub prepared: Leases<PreparedLoad>,
}

/// Preparing the scene loads filed, in filing order: the boundary commits
/// them in that order.
pub struct SceneWork;

impl Work for SceneWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "scenes";
    const AFTER: &'static [&'static str] = &["indexes"];
    type Inputs<'f> = SceneInputs<'f>;
    type Outputs = SceneOutputs;

    fn units(inputs: &SceneInputs<'_>) -> Vec<Duration> {
        vec![SCENE_COST; inputs.scenes.len()]
    }

    fn run(count: usize, inputs: &mut SceneInputs<'_>, outputs: &mut SceneOutputs) {
        let count = count.min(inputs.scenes.len());
        let scenes: Vec<_> = inputs.scenes.drain(..count).collect();
        for request in scenes {
            let (prepared, lease) = inputs.loading.prepare_leased(request);
            outputs.prepared.push(vec![prepared], lease);
        }
    }
}

khora_core::register_work!(SceneWork);

// Filed by hosts; held while the family is off: a load filed is never forgotten.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<SceneLoadRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
