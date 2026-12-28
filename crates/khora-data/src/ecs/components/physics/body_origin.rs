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

//! [`BodyOrigin`]: whether code made a body, or a record gave it.
//!
//! See the book: concepts/physics.md, "What a game save keeps of a body".

/// Where a [`RigidBody`](super::RigidBody) comes from.
///
/// One a game save gave goes on with the motion saved beside it; one that code puts in its
/// place starts as its author says, even before the loaded one was first simulated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BodyOrigin {
    /// Read from a record: a scene, a game save, a stamp, a script's value.
    #[default]
    Read,
    /// Made by code, through one of the body's constructors.
    Made,
}
