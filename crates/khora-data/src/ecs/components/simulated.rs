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

//! [`Simulated`]: the physics provider was given this entity's body.
//!
//! See the book: concepts/physics.md, "What a game save keeps of a body".

use khora_macros::Component;

/// Marks an entity whose body the physics provider was given since the entity is in this world.
///
/// Never saved. A body to add with a [`BodyMotion`](super::BodyMotion) and without
/// this marker was loaded, and goes on with that motion; one with both replaces
/// a body in play, and starts as its author says.
#[derive(Debug, Clone, Copy, Default, Component)]
#[component(domain = Physics, provenance = Derived)]
pub struct Simulated;
