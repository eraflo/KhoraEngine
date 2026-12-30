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

//! The logical device the engine renders with, opened on an adapter.

use std::sync::Arc;

use anyhow::{anyhow, Result};

use super::resilience::GpuHealth;

/// A wgpu device with the engine's features and limits, its queue and its health flags.
pub(super) struct EngineDevice {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    /// Raised by the wgpu error callbacks, read before anything is submitted.
    pub(super) health: Arc<GpuHealth>,
}

impl EngineDevice {
    /// Returns the limits every device of the engine is opened with, whatever the adapter.
    pub(super) fn limits() -> wgpu::Limits {
        wgpu::Limits::default()
    }

    /// Opens a device on `adapter`.
    ///
    /// # Errors
    ///
    /// Fails when the adapter cannot give one with the engine's limits.
    pub(super) async fn open(adapter: &wgpu::Adapter) -> Result<Self> {
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Khora Engine Logical Device"),
                required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
                required_limits: Self::limits(),
                experimental_features: wgpu::ExperimentalFeatures::default(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::default(),
            })
            .await
            .map_err(|e| anyhow!("Failed to create logical device: {}", e))?;
        log::info!("Logical device and command queue created.");

        let health = Arc::new(GpuHealth::default());
        report_errors(&device, &health);

        log::info!("Active device features: {:?}", device.features());
        log::info!("Device limits: {:?}", device.limits());
        Ok(Self {
            device,
            queue,
            health,
        })
    }
}

/// Logs the errors wgpu raises on `device`, and raises `health`'s flags on the fatal ones.
///
/// The callbacks run on wgpu's own threads and outlive any borrow: each holds
/// its own `Arc` of the flags.
fn report_errors(device: &wgpu::Device, health: &Arc<GpuHealth>) {
    let uncaptured_health = Arc::clone(health);
    device.on_uncaptured_error(Arc::new(move |e| {
        // Out-of-memory is fatal and non-recoverable in place; validation
        // and internal errors are logged but only an OOM forces teardown.
        // A refused command stops no frame: whoever reads an image back asks.
        match &e {
            wgpu::Error::OutOfMemory { .. } => {
                log::error!("WGPU uncaptured out-of-memory error: {e:?}");
                uncaptured_health.mark_out_of_memory();
            }
            wgpu::Error::Internal { .. } => {
                log::error!("WGPU uncaptured internal device error: {e:?}");
                uncaptured_health.mark_device_lost();
            }
            wgpu::Error::Validation { .. } => {
                log::error!("WGPU uncaptured validation error: {e:?}");
                uncaptured_health.mark_refused(e.to_string());
            }
        }
    }));

    // A driver crash, reset or destroy lands here: the sticky flag stops
    // the next frame's submission with a fatal, non-panicking error.
    let lost_health = Arc::clone(health);
    device.set_device_lost_callback(move |reason, message| {
        log::error!("WGPU device lost ({reason:?}): {message}");
        lost_health.mark_device_lost();
    });
}
