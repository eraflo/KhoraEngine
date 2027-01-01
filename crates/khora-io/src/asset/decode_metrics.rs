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

//! What the decoding of assets records: how long each took, and how many were decoded.

use khora_core::telemetry::metrics::MetricsResult;
use khora_telemetry::metrics::{CounterHandle, HistogramHandle};
use khora_telemetry::{MetricsRegistry, ScopedMetricTimer};

/// The series `assets.decode_time` and `assets.decoded_total` of a metrics registry.
pub(super) struct DecodeMetrics {
    decode_time_ms: HistogramHandle,
    decoded_total: CounterHandle,
}

impl DecodeMetrics {
    /// Registers the two series in `registry`.
    ///
    /// # Errors
    ///
    /// When `registry` cannot store them.
    pub(super) fn new(registry: &MetricsRegistry) -> MetricsResult<Self> {
        Ok(Self {
            decode_time_ms: registry.register_histogram(
                "assets",
                "decode_time",
                "Asset decoding time",
                "ms",
                vec![1.0, 5.0, 16.0, 33.0, 100.0, 500.0],
            )?,
            decoded_total: registry.register_counter(
                "assets",
                "decoded_total",
                "Total number of assets decoded",
            )?,
        })
    }

    /// Runs `decode`, recording its time, and counting it when it succeeds.
    pub(super) fn record<T, E>(&self, decode: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let _timer = ScopedMetricTimer::new(&self.decode_time_ms);
        let decoded = decode()?;
        if let Err(error) = self.decoded_total.increment() {
            log::warn!("a decoded asset is not counted: {error:?}");
        }
        Ok(decoded)
    }
}
