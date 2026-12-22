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

//! The frame time the DCC aims for: a whole number of the display's periods.

mod cadence;
mod machine_pace;

pub(crate) use cadence::display;
pub use cadence::Cadence;
pub(crate) use machine_pace::{MachinePace, PaceReading};

/// The frame rate an application aims for.
///
/// A rate that is not finite, or not above 0, reads as [`Display`](Self::Display).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum FrameTarget {
    /// One frame per period of the display.
    #[default]
    Display,
    /// At most this many frames a second, rounded down to whole periods of the display.
    Rate(f32),
}

#[cfg(test)]
mod tests;
