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

//! The ids the device gives its resources.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use khora_core::renderer::api::command::{BindGroupId, BindGroupLayoutId, CommandBufferId};
use khora_core::renderer::api::pipeline::{ComputePipelineId, PipelineLayoutId, RenderPipelineId};
use khora_core::renderer::api::resource::{BufferId, SamplerId, TextureId, TextureViewId};
use khora_core::renderer::api::shader::ShaderModuleId;

/// The next id of each kind of resource.
///
/// Each kind counts from zero on its own, and no id is given twice, whichever
/// threads ask.
#[derive(Debug, Default)]
pub(super) struct IdCounters {
    shader_module: AtomicUsize,
    render_pipeline: AtomicUsize,
    compute_pipeline: AtomicU64,
    pipeline_layout: AtomicUsize,
    buffer: AtomicUsize,
    texture: AtomicUsize,
    texture_view: AtomicUsize,
    sampler: AtomicUsize,
    bind_group_layout: AtomicUsize,
    bind_group: AtomicUsize,
    command_buffer: AtomicU64,
}

impl IdCounters {
    /// Returns a shader module's id, given to no other.
    pub(super) fn next_shader_module(&self) -> ShaderModuleId {
        ShaderModuleId(self.shader_module.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a render pipeline's id, given to no other.
    pub(super) fn next_render_pipeline(&self) -> RenderPipelineId {
        RenderPipelineId(self.render_pipeline.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a compute pipeline's id, given to no other.
    pub(super) fn next_compute_pipeline(&self) -> ComputePipelineId {
        ComputePipelineId(self.compute_pipeline.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a pipeline layout's id, given to no other.
    pub(super) fn next_pipeline_layout(&self) -> PipelineLayoutId {
        PipelineLayoutId(self.pipeline_layout.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a buffer's id, given to no other.
    pub(super) fn next_buffer(&self) -> BufferId {
        BufferId(self.buffer.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a texture's id, given to no other.
    pub(super) fn next_texture(&self) -> TextureId {
        TextureId(self.texture.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a texture view's id, given to no other.
    pub(super) fn next_texture_view(&self) -> TextureViewId {
        TextureViewId(self.texture_view.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a sampler's id, given to no other.
    pub(super) fn next_sampler(&self) -> SamplerId {
        SamplerId(self.sampler.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a bind group layout's id, given to no other.
    pub(super) fn next_bind_group_layout(&self) -> BindGroupLayoutId {
        BindGroupLayoutId(self.bind_group_layout.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a bind group's id, given to no other.
    pub(super) fn next_bind_group(&self) -> BindGroupId {
        BindGroupId(self.bind_group.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns a command buffer's id, given to no other.
    pub(super) fn next_command_buffer(&self) -> CommandBufferId {
        CommandBufferId(self.command_buffer.fetch_add(1, Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// One kind of id: its name, and its next id as a number.
    type Kind = (&'static str, fn(&IdCounters) -> u64);

    /// Every kind of id the device gives.
    const KINDS: [Kind; 11] = [
        ("shader module", |ids| ids.next_shader_module().0 as u64),
        ("render pipeline", |ids| ids.next_render_pipeline().0 as u64),
        ("compute pipeline", |ids| ids.next_compute_pipeline().0),
        ("pipeline layout", |ids| ids.next_pipeline_layout().0 as u64),
        ("buffer", |ids| ids.next_buffer().0 as u64),
        ("texture", |ids| ids.next_texture().0 as u64),
        ("texture view", |ids| ids.next_texture_view().0 as u64),
        ("sampler", |ids| ids.next_sampler().0 as u64),
        ("bind group layout", |ids| {
            ids.next_bind_group_layout().0 as u64
        }),
        ("bind group", |ids| ids.next_bind_group().0 as u64),
        ("command buffer", |ids| ids.next_command_buffer().0),
    ];

    /// Each kind of id starts at zero and moves on by one, whatever ids of the
    /// other kinds were given.
    #[test]
    fn each_kind_of_id_counts_on_its_own() {
        let ids = IdCounters::default();
        for (position, (kind, next)) in KINDS.iter().enumerate() {
            // As many as the kind's place, so no two kinds stand at one count.
            for expected in 0..=position as u64 {
                assert_eq!(next(&ids), expected, "{kind}");
            }
        }
        for (position, (kind, next)) in KINDS.iter().enumerate() {
            assert_eq!(
                next(&ids),
                position as u64 + 1,
                "{kind}: the other kinds moved it"
            );
        }
    }

    /// No id is given twice when several threads ask at once.
    #[test]
    fn threads_asking_at_once_are_given_different_ids() {
        const THREADS: u64 = 8;
        const EACH: u64 = 500;
        let ids = IdCounters::default();
        for (kind, next) in KINDS {
            let given: Vec<u64> = std::thread::scope(|scope| {
                let asking: Vec<_> = (0..THREADS)
                    .map(|_| scope.spawn(|| (0..EACH).map(|_| next(&ids)).collect::<Vec<_>>()))
                    .collect();
                asking
                    .into_iter()
                    .flat_map(|thread| thread.join().expect("the thread finishes"))
                    .collect()
            });
            let distinct: BTreeSet<u64> = given.iter().copied().collect();
            assert_eq!(
                distinct,
                (0..THREADS * EACH).collect(),
                "{kind}: every id once, none skipped"
            );
        }
    }
}
