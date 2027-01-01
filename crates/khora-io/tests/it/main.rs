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

//! khora-io integration tests, compiled as one test binary.
//!
//! Each file under `tests/` is its own executable, and each executable is a
//! full link of the crate's dependency tree. New integration tests join this
//! binary as a module instead of adding a file at the root of `tests/`.

mod asset_watch;
mod asset_watch_repeated_saves;
mod asset_watch_root_spellings;
mod assets_requested_off_the_frame;
mod assets_resolved_once_decoded;
mod behavior_components;
mod checkpoints;
mod checkpoints_after_a_filed_return;
mod checkpoints_forgotten;
mod checkpoints_over_followed_stamps;
mod checkpoints_over_scene_loads;
mod compile_problems;
mod compile_problems_found_by_importers;
mod compile_problems_located_in_the_engine_mirror;
mod compile_problems_of_importers_by_any_spelling;
mod compiles_filed_by_ticket;
mod declared_asset_fields;
mod declared_component_scenes;
mod declared_field_hints;
mod declared_names_in_the_catalog;
mod decoder_limits;
mod directives_of_a_project;
mod filed_compiles;
mod game_saves;
mod game_saves_off_the_frame;
mod game_saves_on_several_threads;
mod game_saves_refused_off_the_frame;
mod game_saves_text_base;
mod hot_reload_announcements;
mod hot_reload_from_the_shared_watch;
mod hot_reload_of_misplaced_scripts;
mod hot_reload_of_removed_scripts;
mod hot_reload_on_the_gpu;
mod image_residency;
mod imprints_follow_an_edited_stamp;
mod imprints_made_in_play;
mod index_dependencies;
mod index_kind_names;
mod lists_merged_in_saves;
mod machine_profiles;
mod pack_external_files;
mod pack_limits;
mod pack_scripts;
mod project_compiler;
mod project_indexed_off_the_frame;
mod public_paths;
mod registration_problems;
mod registration_problems_of_an_inherited_name;
mod registration_problems_of_every_refused_module;
mod relayout_problems;
mod restricted_problems;
mod saves_on_disk;
mod scene_files;
mod scene_loads_off_the_frame;
mod script_components;
mod script_pump_across_roots;
mod script_pump_files_requests;
mod shader_overlays_follow_the_project;
mod shipped_scripts;
mod signed_packs;
mod snapshots;
mod stamp_assets;
mod stamp_scenes;
mod stamped_project;
mod stamps_read_off_the_frame;
mod system_components;
mod unit_typed_declarations;
mod user_dirs;
mod zones;
