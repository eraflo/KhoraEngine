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

//! What a load reads: every kind of work waiting, and its budget.

use khora_core::lane::io::Budget;
use khora_core::lane::work::Works;
use khora_macros::LaneInputs;

use super::LoadingFamily;

/// What a load reads: the inputs of every kind of work registered for the
/// family (its requests, who does them), and its budget.
///
/// Nothing of a frame: a run may span several. What a run leaves in a kind's
/// `#[take]` field goes back to its channel.
#[derive(LaneInputs)]
pub struct LoadingInputs<'f> {
    /// Every kind of work's inputs, kinds in order.
    #[works]
    pub works: Works<'f, LoadingFamily>,
    /// The time the run is lent.
    #[budget]
    pub budget: Option<Budget>,
}
