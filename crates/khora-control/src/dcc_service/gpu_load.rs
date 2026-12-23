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

//! How loaded the GPU is, from the frames' own GPU time or a hardware monitor.

use super::FRAME_TIME_MIN_SAMPLES;
use crate::analysis::gpu_load;
use crate::metrics::MetricStore;
use std::time::Duration;

/// Where the GPU's load is read: the frames' GPU time, else the monitor's last reading.
#[derive(Debug, Default)]
pub(super) struct GpuLoad {
    /// Frames in a row that carried no GPU time.
    untimed: usize,
    /// The load a hardware monitor last reported.
    monitor: Option<f32>,
}

impl GpuLoad {
    /// Counts one frame, `timed` on the GPU or not.
    pub(super) fn frame(&mut self, timed: bool) {
        self.untimed = if timed {
            0
        } else {
            self.untimed.saturating_add(1)
        };
    }

    /// Records the `load` a hardware monitor reported.
    pub(super) fn monitor(&mut self, load: f32) {
        self.monitor = Some(load);
    }

    /// Returns the GPU's load for frames of `setpoint`, `None` when nothing measures it.
    ///
    /// The monitor's stands in only while the frames of `store` say nothing of the GPU.
    pub(super) fn read(&self, store: &MetricStore, setpoint: Duration) -> Option<f32> {
        (self.untimed < FRAME_TIME_MIN_SAMPLES)
            .then(|| gpu_load(store, setpoint))
            .flatten()
            .or(self.monitor)
    }
}
