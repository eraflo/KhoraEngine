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

//! A project's behaviors and systems played over a world, from their components to what they write
//! back: saved, reloaded, edited, removed, and what a turn spawns.

mod behavior_budget;
mod behavior_game_saves;
mod behavior_hot_reload;
mod behavior_removal;
mod behavior_session;
mod behavior_write_order;
mod behavior_writeback;
mod behaviors_as_components;
mod behaviors_on_one_entity;
mod contacts;
mod faulted_turns_in_play;
mod guard;
mod imported_systems;
mod save_mid_attack;
mod scene_edit_after_save;
mod scheduled_behaviors_in_negotiation;
mod script_camera_writes;
mod script_component_writes;
mod script_lane_quotes;
mod spawned_in_play;
mod stamps_spawned_in_play;
mod system_budget;
mod system_kind_changes;
mod system_kind_round_trips;
mod system_ref_writes;
mod system_row_order;
mod system_rows_across_components;
mod system_session;
mod system_singleton_encodings;
mod system_singletons;
mod system_sweeps_across_an_edit;
mod systems_run;
mod watchdog_in_play;
