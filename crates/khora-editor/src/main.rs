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

//! Khora Engine Editor application entry point.
//!
//! Thin trampoline. The substance lives in:
//!   - `app/`          — `EditorApp` + `EngineApp`/`PhaseProvider`
//!   - `bootstrap.rs`  — winit + overlay/shell setup, CLI parsing
//!   - `commands/`     — menu actions, save/load/build dispatchers
//!   - `input.rs`      — per-frame input event routing
//!   - `hot_reload.rs` — project VFS hot-reload pump

// Install the tracking allocator so the editor reports the same heap telemetry
// as the runtime/sandbox (memory pressure + allocation-churn feed the DCC). A
// `#[global_allocator]` is a per-binary attribute, so each entry point sets it.
#[global_allocator]
static GLOBAL: khora_sdk::prelude::SaaTrackingAllocator =
    khora_sdk::prelude::SaaTrackingAllocator::new(std::alloc::System);

mod after_index;
mod app;
mod asset_kinds;
mod bootstrap;
mod build_game;
mod camera;
mod chrome;
mod commands;
mod drag_payload;
mod git;
mod gizmo;
mod hot_reload;
mod input;
mod log_capture;
mod merge_driver;
mod ops;
mod panels;
mod picking;
mod play_stamps;
mod project_identity;
mod project_physics;
mod project_reads;
mod project_scripts;
mod project_stamps;
mod project_vfs;
mod scene_io;
mod widgets;

fn main() -> anyhow::Result<()> {
    bootstrap::run()
}

#[cfg(test)]
mod tests;
