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

//! A zone of a running world: opened from its level, and kept as a sheet over it once left.

mod level;
mod level_source;
mod opening;
mod sheet;
mod unnamed;
mod zone_read;

pub(super) use level::{kept, traveller_in, travellers_of, ZoneLevel, TRAVELLER};
pub(super) use level_source::read_level;
pub use level_source::{LevelSource, NoLevels};
pub(super) use opening::{joined, unanswered};
pub use opening::{prepare_zone_with, ZoneOpening};
pub(super) use sheet::{said, write_zone};
pub use sheet::{ZoneSheet, ZoneSheetRequest};
pub use unnamed::SleepSweep;
pub(super) use zone_read::ZoneRead;

#[cfg(test)]
mod tests;
