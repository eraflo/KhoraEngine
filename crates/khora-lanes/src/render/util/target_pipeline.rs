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

//! The one pipeline a lane draws with, kept while its target keeps its key.

use khora_core::lane::io::TargetKey;
use khora_core::renderer::api::pipeline::{PipelineSpec, RenderPipelineId};
use khora_core::renderer::error::RenderError;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;

/// A pipeline and the key of the target it was built for; none until a target is known.
///
/// The pipeline belongs to the `PipelineSystem`: there is nothing to give back.
#[derive(Debug, Default)]
pub(crate) struct TargetPipeline(Option<(TargetKey, RenderPipelineId)>);

impl TargetPipeline {
    /// Holds the pipeline `spec` describes for `key`, built only when the key is new;
    /// without a key, holds none.
    ///
    /// # Errors
    ///
    /// The [`RenderError`] of a pipeline `pipelines` refuses; the one held stays.
    pub fn retarget(
        &mut self,
        device: &dyn GraphicsDevice,
        pipelines: &dyn PipelineSystem,
        key: Option<TargetKey>,
        spec: fn(TargetKey) -> PipelineSpec,
    ) -> Result<(), RenderError> {
        if self.0.map(|(built_for, _)| built_for) != key {
            self.0 = match key {
                Some(key) => Some((key, pipelines.pipeline(device, &spec(key))?)),
                None => None,
            };
        }
        Ok(())
    }

    /// Returns the pipeline held.
    pub fn get(&self) -> Option<RenderPipelineId> {
        self.0.map(|(_, pipeline)| pipeline)
    }
}
