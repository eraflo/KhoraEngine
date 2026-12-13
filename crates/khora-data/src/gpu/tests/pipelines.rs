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

//! A pipeline system that records the render pipelines and inline layouts it
//! is asked for, and refuses every pipeline while told to.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use khora_core::renderer::api::command::{BindGroupLayoutEntry, BindGroupLayoutId};
use khora_core::renderer::api::pipeline::{
    ComputePipelineId, ComputePipelineSpec, LayoutKey, PipelineSpec, RenderPipelineId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::error::RenderError;
use khora_core::renderer::traits::{GraphicsDevice, PipelineSystem};
use khora_core::sync::LockExt;

use super::device::MATERIAL_LAYOUT;

/// The first id this system gives an inline layout; each label has its own.
const FIRST_INLINE_LAYOUT: usize = 100;

/// Records every render pipeline asked of it, with the id it gave, and every
/// inline layout; every material layout is [`MATERIAL_LAYOUT`].
#[derive(Debug, Default)]
pub(crate) struct RecordingPipelines {
    pipelines: Mutex<Vec<(PipelineSpec, RenderPipelineId)>>,
    inline_layouts: Mutex<Vec<(&'static str, Vec<BindGroupLayoutEntry>)>>,
    refuse_pipelines: AtomicBool,
}

impl RecordingPipelines {
    /// Every render pipeline given, with the spec it was asked for, in the order asked.
    pub fn pipelines(&self) -> Vec<(PipelineSpec, RenderPipelineId)> {
        self.pipelines.lock_recovered().clone()
    }

    /// Every inline layout asked for: its label and its entries, in the order first asked.
    pub fn inline_layouts(&self) -> Vec<(&'static str, Vec<BindGroupLayoutEntry>)> {
        self.inline_layouts.lock_recovered().clone()
    }

    /// Makes the system refuse every render pipeline (`true`) or give them again.
    pub fn refuse_pipelines(&self, refuse: bool) {
        self.refuse_pipelines.store(refuse, Ordering::Relaxed);
    }
}

impl PipelineSystem for RecordingPipelines {
    fn layout(
        &self,
        _device: &dyn GraphicsDevice,
        _key: LayoutKey,
        _variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        Ok(MATERIAL_LAYOUT)
    }
    fn inline_layout(
        &self,
        _device: &dyn GraphicsDevice,
        label: &'static str,
        entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        let mut layouts = self.inline_layouts.lock_recovered();
        let index = match layouts.iter().position(|(known, _)| *known == label) {
            Some(index) => index,
            None => {
                layouts.push((label, entries.to_vec()));
                layouts.len() - 1
            }
        };
        Ok(BindGroupLayoutId(FIRST_INLINE_LAYOUT + index))
    }
    fn pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        if self.refuse_pipelines.load(Ordering::Relaxed) {
            return Err(RenderError::Internal("no pipeline".into()));
        }
        let mut pipelines = self.pipelines.lock_recovered();
        let id = RenderPipelineId(pipelines.len() + 1);
        pipelines.push((spec.clone(), id));
        Ok(id)
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        unreachable!("the recorded work builds no compute pipeline")
    }
}
