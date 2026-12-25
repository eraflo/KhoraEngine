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

//! # Khora Data
//!
//! The data layer: the CRPECS ECS and scene persistence, the domain Flows that
//! project the World into Views for the lanes, and the asset caches and GPU
//! residency those Views draw from.

#![warn(missing_docs)]

pub mod assets;
pub mod ecs;
pub mod flow;
pub mod gpu;
pub mod physics;
pub mod render;
pub mod residency;
pub mod scene;
pub mod ui;

pub use assets::AssetEviction;
pub use assets::AssetStore;
pub use gpu::{EnvironmentMap, IblBaker, IblSource};
pub use ui::components::*;

/// `khora_core`, as the exported macros name it.
///
/// They expand in a crate depending on neither it nor `inventory`.
#[doc(hidden)]
pub use khora_core as __core;

/// `inventory`, as the exported macros name it.
#[doc(hidden)]
pub use inventory as __inventory;

#[cfg(test)]
mod tests;
