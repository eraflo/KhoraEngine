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

//! The declarative description of a compute pipeline, and its cache key.

use super::spec::LayoutSpec;
use crate::renderer::api::shader::ShaderVariantKey;

/// Declarative description of a compute pipeline, the compute counterpart of
/// [`PipelineSpec`](super::PipelineSpec).
///
/// The backend caches the built pipeline by [`ComputePipelineKey`].
#[derive(Debug, Clone)]
pub struct ComputePipelineSpec {
    /// Debug label.
    pub label: &'static str,
    /// Logical shader module name (e.g. `"khora::pipelines::light_culling"`).
    pub shader: &'static str,
    /// Shader specialization. `empty()` default.
    pub variant: ShaderVariantKey,
    /// Bind-group layouts, in group order (0..N).
    pub bind_group_layouts: Vec<LayoutSpec>,
    /// Compute shader entry point.
    pub entry_point: &'static str,
}

impl ComputePipelineSpec {
    /// Returns the cache key: shader, entry point and variant, which fix the
    /// rest of the compute configuration.
    pub fn key(&self) -> ComputePipelineKey {
        ComputePipelineKey {
            shader: self.shader,
            entry_point: self.entry_point,
            variant: self.variant.clone(),
        }
    }
}

/// Cache identity for a compute pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ComputePipelineKey {
    /// Logical shader name.
    pub shader: &'static str,
    /// Compute entry point: two entries of one shader are two pipelines.
    pub entry_point: &'static str,
    /// Shader variant.
    pub variant: ShaderVariantKey,
}

#[cfg(test)]
mod tests {
    use super::ComputePipelineSpec;
    use crate::renderer::api::shader::ShaderVariantKey;

    #[test]
    fn two_entries_of_one_compute_shader_are_two_keys() {
        let spec = |entry_point| ComputePipelineSpec {
            label: "two entries",
            shader: "khora::pipelines::light_culling",
            variant: ShaderVariantKey::empty(),
            bind_group_layouts: Vec::new(),
            entry_point,
        };
        assert_ne!(spec("cs_main").key(), spec("cs_other").key());
        assert_eq!(spec("cs_main").key(), spec("cs_main").key());
    }
}
