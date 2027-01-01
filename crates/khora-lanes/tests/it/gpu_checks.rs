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

//! What the tests of several families ask of a fake GPU.

use std::collections::HashSet;
use std::ops::Range;

use khora_core::renderer::api::pipeline::PipelineSpec;
use khora_core::renderer::api::resource::TextureFormat;
use khora_testkit::{FakeGpu, GpuKind, RecordedPass};

/// Asserts that what a lane made on `gpu` was destroyed, once, and nothing else was.
///
/// What the GPU did [`aside`](FakeGpu::aside) is not the lane's.
pub fn assert_everything_released(gpu: &FakeGpu) {
    let made = gpu.made();
    let destroyed = gpu.destroyed();

    let leaked: Vec<String> = made
        .iter()
        .filter(|made| !destroyed.contains(&(made.kind(), made.id)))
        .map(|made| format!("{:?} #{} {:?}", made.kind(), made.id, made.label))
        .collect();
    assert!(leaked.is_empty(), "left alive: {leaked:#?}");

    let foreign: Vec<_> = destroyed
        .iter()
        .filter(|(kind, id)| {
            !made
                .iter()
                .any(|made| (made.kind(), made.id) == (*kind, *id))
        })
        .collect();
    assert!(
        foreign.is_empty(),
        "the lane destroys what it does not own: {foreign:?}"
    );

    let mut seen = HashSet::new();
    let twice: Vec<_> = destroyed
        .iter()
        .filter(|entry| !seen.insert(**entry))
        .collect();
    assert!(twice.is_empty(), "destroyed twice: {twice:?}");
}

/// Returns the bytes of the buffers a lane made on `gpu` and did not destroy.
pub fn bytes_held(gpu: &FakeGpu) -> u64 {
    gpu.made_of(GpuKind::Buffer)
        .iter()
        .filter(|made| !gpu.is_destroyed(GpuKind::Buffer, made.id))
        .map(|made| made.size())
        .sum()
}

/// Returns the vertices, or the indices, and the instances of each draw of `pass`.
///
/// # Panics
///
/// Panics when a draw is indexed and `indexed` says none is, or the reverse.
pub fn ranges_drawn(pass: &RecordedPass, indexed: bool) -> Vec<(Range<u32>, Range<u32>)> {
    pass.draws
        .iter()
        .map(|draw| {
            assert_eq!(draw.indexed, indexed, "{draw:?}");
            (draw.vertices.clone(), draw.instances.clone())
        })
        .collect()
}

/// Returns the format of each colour target of `spec`.
pub fn color_formats(spec: &PipelineSpec) -> Vec<TextureFormat> {
    spec.color_targets
        .iter()
        .map(|target| target.format)
        .collect()
}

/// Returns the little-endian `f32`s of `bytes`.
pub fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}
