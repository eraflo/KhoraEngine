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

//! The game time an instance has not been given yet.

/// The time an instance is owed: what a frame its rate skipped, or the fuel missed, did not give it.
#[derive(Debug, Default)]
pub struct Owed {
    /// Game seconds since its last turn, handed to its next turn as its
    /// `delta`: a frame a rate skipped or the fuel missed is not lost time.
    pub time: f32,
    /// Game seconds its next `Update` is owed past [`time`](Self::time): time an earlier turn
    /// counted its countdowns down with but stopped before its `Update` ran.
    pub update: f32,
    /// The fixed steps its `FixedUpdate` is owed, each the step it was taken
    /// at, oldest first, up to the engine's step cap; they run first next turn.
    pub fixed: Vec<f32>,
    /// For a rate-limited behavior, the seconds until its next turn is due;
    /// first set at a phase its entity decides, spreading its instances.
    pub until: Option<f32>,
}
