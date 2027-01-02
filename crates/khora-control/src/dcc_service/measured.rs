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

//! What the decision thread measured of the machine and of the frames.

use std::time::Instant;

use super::gpu_load::GpuLoad;
use crate::metrics::MetricStore;
use khora_data::ecs::layout::LayoutAdvisor;

/// The measures the heuristics and the layout advice are made from.
#[derive(Default)]
pub(super) struct Measured {
    /// Every metric received, over its last samples.
    pub(super) store: MetricStore,
    /// How loaded the GPU is.
    pub(super) gpu_load: GpuLoad,
    /// Turns per-component access telemetry into a layout recommendation.
    pub(super) layout_advisor: LayoutAdvisor,
    /// When the hardware monitor was last read: its sensors are slow to read,
    /// and heat and charge move slowly.
    pub(super) hardware_read: Option<Instant>,
}
