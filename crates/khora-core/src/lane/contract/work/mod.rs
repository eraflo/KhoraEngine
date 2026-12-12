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

//! A kind of work a family does, added by registration: its inputs, its
//! outputs, what each unit costs and how units are done.
//!
//! A family's lane takes every registered kind through one `#[works]` input
//! field, [`Works`], and one `#[works]` output field, [`WorkOutputs`]: adding a
//! kind changes neither the family nor its lanes, and the family's contention
//! stays derived from each kind's typed declarations.

use std::time::Duration;

use crate::lane::family::LaneFamily;
use crate::lane::io::{LaneInputs, LaneOutputs};

mod fetched;
mod work_outputs;
mod work_registration;
mod works;

pub use work_outputs::WorkOutputs;
pub use work_registration::WorkRegistration;
pub use works::Works;

/// One kind of work of a family: the requests it reads, the results it
/// stages, what each unit waiting costs, and how units are done.
///
/// Registered with [`register_work!`](crate::register_work).
pub trait Work: Send + Sync + 'static {
    /// The family whose lanes do this work.
    type Family: LaneFamily;
    /// The kind's name, as [`AFTER`](Self::AFTER) and diagnostics name it.
    const NAME: &'static str;
    /// The names of the kinds of the same family done before this one.
    const AFTER: &'static [&'static str];
    /// What the kind reads: its requests, its resources.
    type Inputs<'f>: LaneInputs<'f>;
    /// What the kind hands on.
    type Outputs: for<'f> LaneOutputs<'f> + Default + Send + 'static;

    /// Returns what each unit waiting in `inputs` costs, in the order units are done.
    fn units(inputs: &Self::Inputs<'_>) -> Vec<Duration>;

    /// Does the first `count` units of `inputs`, writing what they make into `outputs`.
    ///
    /// What it leaves in `inputs` goes back to its requests' channel after the run.
    fn run(count: usize, inputs: &mut Self::Inputs<'_>, outputs: &mut Self::Outputs);
}
