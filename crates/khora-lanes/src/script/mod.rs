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

//! The script family: its lane, which runs the behaviours of the frame's
//! entities within their fuel, the scripting runtime it locks, and its registration.

mod attached;
mod budget;
mod events;
mod family;
mod frame;
mod lane;
mod lifecycle;
mod problems;
mod registration;
pub mod report;
mod rows_read;
pub mod runtime;
mod turns;
pub mod watchdog;

pub use events::intake;
pub use family::{ScriptFamily, ScriptOutputs};
pub use frame::run_behaviors;
pub use intake::take_in;
pub use lane::*;
pub use lifecycle::persistence;
pub use lifecycle::restored::Restored;
pub use lifecycle::resumption;
pub use report::{Resumed, ScriptRunReport, Slow};
pub use rows_read::RowsRead;
pub use runtime::{Body, FuelDemand, Instance, Pending, ReloadReport, ScriptRuntime};
pub use turns::critical_turns::CriticalTurns;
pub use turns::owed::Owed;
pub use turns::turn_cost::TurnCost;
pub use watchdog::{WATCHDOG_FAULT, WATCHDOG_WARN};

#[cfg(test)]
mod tests;
