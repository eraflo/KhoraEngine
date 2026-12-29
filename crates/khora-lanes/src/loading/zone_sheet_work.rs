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

//! The sheets of the zones left: one unit per sheet, written off the frame.

use std::time::Duration;

use khora_core::lane::work::Work;
use khora_data::scene::ZoneSheetRequest;
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;

/// What a sheet costs on the host whatever it holds, about: the level read again.
const SHEET_COST: Duration = Duration::from_millis(2);

/// What an entity adds to it, about: written as a record, compared, let go.
const ENTITY_COST: Duration = Duration::from_micros(10);

/// The sheets of the zones left.
#[derive(LaneInputs)]
pub struct ZoneSheetInputs {
    /// The sheets filed since the last run.
    #[take]
    pub sheets: Vec<ZoneSheetRequest>,
}

/// Nothing: a sheet holds what was written of it.
#[derive(LaneOutputs, Default)]
pub struct ZoneSheetOutputs {}

/// Writing the sheets of the zones left, in filing order.
pub struct ZoneSheetWork;

impl Work for ZoneSheetWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "zone sheets";
    const AFTER: &'static [&'static str] = &["saves"];
    type Inputs<'f> = ZoneSheetInputs;
    type Outputs = ZoneSheetOutputs;

    fn units(inputs: &ZoneSheetInputs) -> Vec<Duration> {
        let cost = |entities: usize| SHEET_COST + ENTITY_COST * entities as u32;
        let sheets = inputs.sheets.iter();
        sheets.map(|request| cost(request.entities)).collect()
    }

    fn run(count: usize, inputs: &mut ZoneSheetInputs, _outputs: &mut ZoneSheetOutputs) {
        let count = count.min(inputs.sheets.len());
        for request in inputs.sheets.drain(..count) {
            // One that cannot be written says so itself, and is written when next needed.
            let _ = request.sheet.write();
        }
    }
}

khora_core::register_work!(ZoneSheetWork);

// Filed as a zone is closed; held while the family is off: what was done there is never lost.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<ZoneSheetRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
