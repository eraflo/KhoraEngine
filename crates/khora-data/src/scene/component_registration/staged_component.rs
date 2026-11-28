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

//! [`StagedComponent`], a component read from a save, not yet in any world.

use super::PendingComponent;
use crate::scene::record::ReportEntry;

/// A component read from a save, not yet in any world.
///
/// A load reads every component before it adds any, so one that cannot be read
/// leaves the world as it was.
pub struct StagedComponent {
    /// The component, ready to add.
    pub component: Box<dyn PendingComponent>,
    /// What reading it adapted — paths only; the load names the entity.
    pub report: Vec<ReportEntry>,
}
