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

//! [`GpuReach`]: what the GPU copies are made with.

use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;

use super::SharedSamplers;

/// What the GPU copies are made with: the device, its pipeline system and the shared samplers.
#[derive(Clone, Copy)]
pub struct GpuReach<'a> {
    /// The graphics device.
    pub device: &'a dyn GraphicsDevice,
    /// The pipeline system, for the layouts a copy binds.
    pub pipelines: &'a dyn PipelineSystem,
    /// The samplers every copy shares.
    pub samplers: &'a SharedSamplers,
}
