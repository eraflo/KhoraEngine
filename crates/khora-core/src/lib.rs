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

//! # Khora Core
//!
//! Foundational crate containing traits, core types, and interface contracts
//! that define the engine's architecture.

#![warn(missing_docs)]

pub mod agent;
pub mod app;
pub mod asset;
pub mod audio;
pub mod engine_context;

pub mod ecs;
pub mod event;
pub mod gpu;
pub mod graph;
pub mod interpolation;
pub mod lane;
pub mod math;
pub mod memory;
pub mod merge;
pub mod physics;
pub mod platform;
pub mod problems;
pub mod projection;
pub mod renderer;
pub mod residency;
pub mod runtime;
pub mod scene;
pub mod script;
pub mod sync;
pub mod telemetry;
pub mod time;
pub mod ui;
pub mod util;

pub use engine_context::EngineContext;
pub use runtime::{Backends, Resources, Runtime, Services};
pub use util::stopwatch::Stopwatch;

/// The registry crate the exported registration macros submit through.
#[doc(hidden)]
pub use inventory as __inventory;
