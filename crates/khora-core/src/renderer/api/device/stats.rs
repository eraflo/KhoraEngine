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

//! Performance statistics for the rendering system.

use super::GpuFrameTime;

/// A collection of performance statistics for a single rendered frame.
#[derive(Debug, Clone, Default)]
pub struct RenderStats {
    /// A sequential counter for rendered frames.
    pub frame_number: u64,
    /// The GPU execution time of the frame's passes, from timestamp queries,
    /// smoothed over a few frames for display.
    ///
    /// `None` when the backend has no timestamp queries, or before its first reading.
    pub gpu_main_pass_time_ms: Option<f32>,
    /// The GPU execution time of the whole frame, from timestamp queries,
    /// smoothed over a few frames for display.
    ///
    /// `None` when the backend has no timestamp queries, or before its first reading.
    pub gpu_frame_total_time_ms: Option<f32>,
    /// The raw GPU time of the latest frame read back, and which frame it was.
    ///
    /// `None` when the backend has no timestamp queries, or before its first
    /// reading. Unsmoothed: what the frame's report to the DCC carries.
    pub gpu_frame: Option<GpuFrameTime>,
}
