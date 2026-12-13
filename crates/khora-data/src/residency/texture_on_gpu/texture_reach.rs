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

//! [`TextureReach`]: what a texture's GPU copy is made with.

use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;

/// What a texture's GPU copy is made with: the device, and the pipeline system its mip chain is drawn with.
#[derive(Clone, Copy)]
pub struct TextureReach<'a> {
    /// The graphics device the texture is uploaded to.
    pub device: &'a dyn GraphicsDevice,
    /// The pipeline system the mip chain's downsample pipeline is asked of.
    pub pipelines: &'a dyn PipelineSystem,
}
