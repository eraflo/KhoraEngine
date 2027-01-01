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

//! A pipeline system without a shader: it answers every request with an id of
//! its own, and keeps what it was asked.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use khora_core::renderer::api::command::{BindGroupLayoutEntry, BindGroupLayoutId};
use khora_core::renderer::api::pipeline::{
    ComputePipelineId, ComputePipelineSpec, LayoutKey, PipelineSpec, RenderPipelineId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::error::RenderError;
use khora_core::renderer::traits::{GraphicsDevice, PipelineSystem};
use khora_core::sync::LockExt;

/// The number of the first thing it hands out: a fake GPU never counts that far.
pub const PIPELINE_SYSTEM_IDS: usize = 1_000_000;

/// A pipeline system that answers every request with a fresh id and keeps its spec.
#[derive(Debug, Default)]
pub struct FakePipelines {
    handed: AtomicUsize,
    pipelines: Mutex<Vec<(RenderPipelineId, PipelineSpec)>>,
    compute_pipelines: Mutex<Vec<(ComputePipelineId, ComputePipelineSpec)>>,
    layouts: Mutex<Vec<(BindGroupLayoutId, LayoutKey)>>,
    inline_layouts: Mutex<Vec<InlineLayout>>,
    /// The shaders whose pipelines it refuses.
    refused: Mutex<Vec<&'static str>>,
    /// Tells the render pipelines it refuses.
    refused_pipelines: Mutex<Option<RefusesPipeline>>,
    /// Tells the variants whose layouts it refuses.
    refused_layouts: Mutex<Option<RefusesVariant>>,
    /// The modules it composes; `None` composes every name.
    composed: Option<Vec<String>>,
    overlays: Mutex<Overlays>,
}

impl FakePipelines {
    /// Returns a pipeline system that composes `modules` only.
    pub fn composing(modules: &[&str]) -> Self {
        Self {
            composed: Some(modules.iter().map(|module| (*module).to_owned()).collect()),
            ..Self::default()
        }
    }

    /// Refuses every pipeline of `shader` from now on.
    pub fn refuse(&self, shader: &'static str) {
        self.refused.lock_recovered().push(shader);
    }

    /// Refuses each render pipeline `refuses` holds of, from now on.
    pub fn refuse_pipelines(&self, refuses: RefusesPipeline) {
        *self.refused_pipelines.lock_recovered() = Some(refuses);
    }

    /// Refuses the named layout of each variant `refuses` holds of, from now on.
    pub fn refuse_layouts(&self, refuses: RefusesVariant) {
        *self.refused_layouts.lock_recovered() = Some(refuses);
    }

    /// Refuses nothing from now on.
    pub fn refuse_nothing(&self) {
        self.refused.lock_recovered().clear();
        *self.refused_pipelines.lock_recovered() = None;
        *self.refused_layouts.lock_recovered() = None;
    }

    /// Returns the render pipelines asked for, in order.
    pub fn pipelines(&self) -> Vec<(RenderPipelineId, PipelineSpec)> {
        self.pipelines.lock_recovered().clone()
    }

    /// Returns the render pipelines of `shader` asked for, in order.
    pub fn of(&self, shader: &str) -> Vec<(RenderPipelineId, PipelineSpec)> {
        let mut asked = self.pipelines();
        asked.retain(|(_, spec)| spec.shader == shader);
        asked
    }

    /// Returns what the render pipeline `id` was asked with.
    ///
    /// # Panics
    ///
    /// Panics when it handed out no such pipeline.
    pub fn spec(&self, id: RenderPipelineId) -> PipelineSpec {
        let mut asked = self.pipelines().into_iter();
        asked
            .find_map(|(of, spec)| (of == id).then_some(spec))
            .unwrap_or_else(|| panic!("{id:?} is not a pipeline asked here"))
    }

    /// Returns the compute pipelines asked for, in order.
    pub fn compute_pipelines(&self) -> Vec<(ComputePipelineId, ComputePipelineSpec)> {
        self.compute_pipelines.lock_recovered().clone()
    }

    /// Returns the named layouts asked for, in order.
    pub fn layouts(&self) -> Vec<(BindGroupLayoutId, LayoutKey)> {
        self.layouts.lock_recovered().clone()
    }

    /// Returns the layouts asked for by their entries, in order.
    pub fn inline_layouts(&self) -> Vec<InlineLayout> {
        self.inline_layouts.lock_recovered().clone()
    }

    /// Returns every overlay set, as a module and its source, in order.
    pub fn overlays(&self) -> Vec<(String, String)> {
        self.overlays.lock_recovered().set.clone()
    }

    /// Returns each module's last overlay set since the last clear.
    pub fn held_overlays(&self) -> BTreeMap<String, String> {
        self.overlays.lock_recovered().held.clone()
    }

    /// Returns how many times the overlays were cleared.
    pub fn overlay_clears(&self) -> usize {
        self.overlays.lock_recovered().clears
    }

    /// Returns a number it handed out to nothing else.
    fn next(&self) -> usize {
        PIPELINE_SYSTEM_IDS + self.handed.fetch_add(1, Ordering::SeqCst)
    }

    /// Checks that the pipelines of `shader` are not refused.
    fn check(&self, shader: &str) -> Result<(), RenderError> {
        if self.refused.lock_recovered().contains(&shader) {
            return Err(RenderError::Internal(format!("{shader} refused")));
        }
        Ok(())
    }
}

impl PipelineSystem for FakePipelines {
    fn layout(
        &self,
        _device: &dyn GraphicsDevice,
        key: LayoutKey,
        variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        let refuses = *self.refused_layouts.lock_recovered();
        if refuses.is_some_and(|refuses| refuses(variant)) {
            return Err(RenderError::Internal(format!("{key:?} refused")));
        }
        let id = BindGroupLayoutId(self.next());
        self.layouts.lock_recovered().push((id, key));
        Ok(id)
    }

    fn inline_layout(
        &self,
        _device: &dyn GraphicsDevice,
        label: &'static str,
        entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        let id = BindGroupLayoutId(self.next());
        self.inline_layouts.lock_recovered().push(InlineLayout {
            id,
            label,
            entries: entries.to_vec(),
        });
        Ok(id)
    }

    fn pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        self.check(spec.shader)?;
        let refuses = *self.refused_pipelines.lock_recovered();
        if refuses.is_some_and(|refuses| refuses(spec)) {
            return Err(RenderError::Internal("pipeline refused".into()));
        }
        let id = RenderPipelineId(self.next());
        self.pipelines.lock_recovered().push((id, spec.clone()));
        Ok(id)
    }

    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        self.check(spec.shader)?;
        let id = ComputePipelineId(self.next() as u64);
        let mut asked = self.compute_pipelines.lock_recovered();
        asked.push((id, spec.clone()));
        Ok(id)
    }

    fn composes(&self, logical_path: &str) -> bool {
        let composed = self.composed.as_ref();
        composed.is_none_or(|modules| modules.iter().any(|module| module == logical_path))
    }

    fn set_overlay_source(&self, logical_path: &str, source: String) {
        let mut overlays = self.overlays.lock_recovered();
        (overlays.set).push((logical_path.to_owned(), source.clone()));
        overlays.held.insert(logical_path.to_owned(), source);
    }

    fn clear_overlays(&self) {
        let mut overlays = self.overlays.lock_recovered();
        overlays.held.clear();
        overlays.clears += 1;
    }
}

/// Tells whether a render pipeline is refused.
type RefusesPipeline = fn(&PipelineSpec) -> bool;

/// Tells whether a variant is refused.
type RefusesVariant = fn(&ShaderVariantKey) -> bool;

/// A layout asked for by its entries.
#[derive(Debug, Clone)]
pub struct InlineLayout {
    /// What it answered.
    pub id: BindGroupLayoutId,
    /// The name given to it.
    pub label: &'static str,
    /// What it binds.
    pub entries: Vec<BindGroupLayoutEntry>,
}

/// The overlays of shader modules it was handed.
#[derive(Debug, Default)]
struct Overlays {
    /// Every module and source set, in order.
    set: Vec<(String, String)>,
    /// Each module's last source set since the last clear.
    held: BTreeMap<String, String>,
    clears: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeGpu;

    #[test]
    fn a_layout_is_refused_by_its_variant_until_nothing_is() {
        let (gpu, pipelines) = (FakeGpu::new(), FakePipelines::default());
        let layout = || {
            let plain = ShaderVariantKey::default();
            pipelines.layout(&gpu, LayoutKey::Camera, &plain)
        };

        pipelines.refuse_layouts(|variant| *variant != ShaderVariantKey::default());
        assert!(layout().is_ok(), "another variant is refused");
        pipelines.refuse_layouts(|_| true);
        assert!(layout().is_err());
        pipelines.refuse_nothing();
        assert!(layout().is_ok());

        assert_eq!(pipelines.layouts().len(), 2, "a refused one is not kept");
    }

    #[test]
    fn a_clear_drops_the_overlays_held_and_keeps_what_was_set() {
        let pipelines = FakePipelines::composing(&["a"]);
        assert!(pipelines.composes("a") && !pipelines.composes("b"));

        pipelines.set_overlay_source("a", "first".to_owned());
        pipelines.set_overlay_source("a", "second".to_owned());
        assert_eq!(pipelines.held_overlays()["a"], "second");
        pipelines.clear_overlays();

        assert!(pipelines.held_overlays().is_empty());
        assert_eq!(pipelines.overlay_clears(), 1);
        let set = pipelines.overlays();
        assert_eq!(
            set.iter().map(|(_, s)| s).collect::<Vec<_>>(),
            ["first", "second"]
        );
    }
}
