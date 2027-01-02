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

//! The script family's agent: what it reads, hands its lane, reports and bids.

mod collision_to_behavior_test;
mod epochs;
pub mod fixtures;
mod input_from_script_test;
mod project;
mod runs;
mod script_component_reads;
mod script_defined_components;
mod script_delivery_test;
mod script_fuel_each_frame;
mod script_intake;
mod script_offer_rows;
mod scripts_after_a_return;
mod shipped_script_runs_test;
mod spawns_through_the_agent;
mod staged_reloads;
mod unlent_runs;
