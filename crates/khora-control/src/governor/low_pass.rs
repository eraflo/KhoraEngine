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

//! A running estimate of a time, weighed by how long each frame lasts.

/// How many frames in a row may leave a time unmeasured before its estimate is
/// forgotten: past it, the frames say nothing of it any more.
const FORGOTTEN_AFTER: u32 = 10;

/// A low-pass over a span of frame time.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct LowPass {
    /// The estimate, in seconds; `None` until a sample was taken.
    estimate: Option<f64>,
    /// Frame time, in seconds, the estimate has measured since it started.
    ///
    /// Until it spans the filter's time, the estimate is a plain mean weighed
    /// by duration, so no one frame weighs more than its share.
    measured: f64,
    /// The frames in a row that did not measure it.
    missed: u32,
}

impl LowPass {
    /// Takes `sample` from a frame of `seconds`, over a span of `filter` seconds.
    pub(super) fn take(&mut self, sample: f64, seconds: f64, filter: f64) {
        let alpha = if self.measured < filter {
            seconds / (self.measured + seconds)
        } else {
            1.0 - (-seconds / filter).exp()
        };
        self.measured += seconds;
        self.missed = 0;
        self.estimate = Some(match self.estimate {
            Some(estimate) => estimate + alpha * (sample - estimate),
            None => sample,
        });
    }

    /// Notes a frame that did not measure it, which moves no estimate.
    ///
    /// After [`FORGOTTEN_AFTER`] in a row nothing is known any more.
    pub(super) fn miss(&mut self) {
        self.missed = self.missed.saturating_add(1);
        if self.missed >= FORGOTTEN_AFTER {
            *self = Self::default();
        }
    }

    /// Returns the estimate, in seconds; `None` until a sample was taken.
    pub(super) fn estimate(&self) -> Option<f64> {
        self.estimate
    }

    /// Returns the frame time measured, in seconds.
    pub(super) fn measured(&self) -> f64 {
        self.measured
    }
}
