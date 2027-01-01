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

//! khora-sdk integration tests, compiled as one test binary.
//!
//! Each file under `tests/` is its own executable, and each executable is a
//! full link of the crate's dependency tree. New integration tests join this
//! binary as a module instead of adding a file at the root of `tests/`.

mod activation;
mod app_provides_to_the_runtime;
mod asset_ref_default;
mod asset_value_bindings;
mod assets_decoded_off_the_frame;
mod assets_kept_by_pins;
mod assets_made_in_code;
mod camera_aspect_follows_target;
mod camera_view_reaches_lanes;
mod checkpoint_equals_a_load;
mod checkpoints;
mod decision_watch_in_the_runtime;
mod declared_components;
mod defaults;
mod directives_for_old_saves;
mod editor_shader_sources;
mod engine_names;
mod frame_boundary;
mod frame_report;
mod frame_target;
mod frame_target_reaches_lanes;
mod game_and_machine_identity;
mod game_saves;
mod game_saves_off_the_frame;
mod games_without_a_missing_mod;
mod host_monitors;
mod kind_of_a_game;
mod lane_agents_at_boot;
mod looks_of_game_kinds;
mod overlay_families;
mod overlay_host_views;
mod pass_order;
mod physics_step_setting;
mod problems_without_scripts;
mod project_indexed_off_the_frame;
mod protocol;
mod quotes_follow_the_target;
#[cfg(windows)]
mod reference_images;
mod refusals_in_the_runtime;
mod reload_after_an_emptied_module;
mod removed_phases;
mod render_doubles;
mod render_family_at_boot;
mod rig;
mod runtime_config_file;
mod saved_shapes;
mod saves_once_zones_are_forgotten;
mod scene_loads_off_the_frame;
mod script_catalog;
mod script_problems;
mod script_problems_after_remount;
mod script_problems_after_unmount;
mod scripts_compiled_off_the_frame;
mod scripts_mount_sequences;
mod scripts_mounted_by_ticket;
mod scripts_mounted_while_running;
mod scripts_outside_the_script_folder;
mod scripts_scoped_to_a_marker;
mod scripts_switched_on_in_before_frame;
mod scripts_unmounted_after_play;
mod sections_at_boot;
mod sections_of_a_game;
mod staged_bootstrap;
mod stamp_library;
mod startup_readiness;
mod system_components;
mod ui_family;
mod zones;
mod zones_and_loads;
mod zones_in_a_save;
mod zones_of_a_project_opened_later;
