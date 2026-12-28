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

//! The game saves: one unit per save, written off the frame.

use std::sync::Arc;
use std::time::Duration;

use khora_core::lane::work::Work;
use khora_data::scene::saving::{GameSaveRequest, GameSaving};
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;

/// What a save costs on the host whatever it holds, about: the level read, the file synced.
const SAVE_COST: Duration = Duration::from_millis(5);

/// What an entity adds to it, about: written as a record, compared, let go.
const ENTITY_COST: Duration = Duration::from_micros(10);

/// The game saves filed, and who writes them.
#[derive(LaneInputs)]
pub struct SaveInputs<'f> {
    /// The game saves filed since the last run.
    #[take]
    pub saves: Vec<GameSaveRequest>,
    /// Who writes them.
    #[resource]
    pub saving: &'f Arc<dyn GameSaving>,
}

/// Nothing: a save's outcome is filed under its ticket.
#[derive(LaneOutputs, Default)]
pub struct SaveOutputs {}

/// Writing the game saves filed, in filing order.
pub struct SaveWork;

impl Work for SaveWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "saves";
    const AFTER: &'static [&'static str] = &["compiles"];
    type Inputs<'f> = SaveInputs<'f>;
    type Outputs = SaveOutputs;

    fn units(inputs: &SaveInputs<'_>) -> Vec<Duration> {
        let cost = |entities: usize| SAVE_COST + ENTITY_COST * entities as u32;
        let saves = inputs.saves.iter();
        saves.map(|save| cost(save.photo.entity_count())).collect()
    }

    fn run(count: usize, inputs: &mut SaveInputs<'_>, _outputs: &mut SaveOutputs) {
        let count = count.min(inputs.saves.len());
        for request in inputs.saves.drain(..count) {
            inputs.saving.save(request);
        }
    }
}

khora_core::register_work!(SaveWork);

// Filed by hosts; held while the family is off: a save filed is never forgotten.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<GameSaveRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
