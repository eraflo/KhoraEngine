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

//! The wgpu graphics backend: device, pipeline system, render system and their support.

mod backend;
mod color_depth_target;
mod command;
mod conversions;
mod device;
mod engine_device;
mod flag_bridge;
mod gpu_health;
mod gpu_readings;
pub(crate) mod graphics_context;
mod offscreen;
mod pipeline_system;
mod profiler;
mod resilience;
mod system;

pub use self::offscreen::{OffscreenAdapter, OffscreenRenderSystem};
pub use self::pipeline_system::WgpuPipelineSystem;
pub use self::system::WgpuRenderSystem;

#[cfg(test)]
mod tests;
