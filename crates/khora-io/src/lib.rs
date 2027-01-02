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

//! # Khora I/O
//!
//! I/O services for asset loading, VFS, and scene serialization.
//! These are on-demand services, not agents — they don't participate
//! in GORNA strategy negotiation.

pub mod asset;
mod asset_stamps;
pub mod checkpoints;
pub mod fs;
pub mod game_saves;
pub mod levels;
pub mod profiles;
mod reader_stamps;
pub mod scene_loads;
pub mod script;
pub mod serialization;
pub mod systems;
mod tickets;
pub mod trust;
pub mod user_dirs;
pub mod zones;
