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

//! The physics family's agent over a world: what reaches the simulation, what
//! comes back from it, and the step it runs at — a game setting, never a
//! GORNA strategy.

mod authored_physics;
mod authored_physics_edges;
mod bodies_after_a_return;
mod bodies_of_a_zone_put_back;
mod bodies_over_a_patched_level;
mod bodies_replaced_between_frames;
pub mod fixtures;
mod physics_agent_tests;
mod physics_lane_contacts_test;
mod replaced_bodies;
mod rig;
mod saved_simulation;
mod stacked_bodies;
mod stepping;
