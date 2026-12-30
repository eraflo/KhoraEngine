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

//! Which graphics adapter an offscreen renderer runs on.

use crate::graphics::wgpu::backend::WgpuBackendSelector;
use crate::graphics::wgpu::device::WgpuDevice;
use crate::graphics::wgpu::engine_device::EngineDevice;
use anyhow::{anyhow, Result};
use khora_core::renderer::api::device::BackendSelectionConfig;
use khora_core::renderer::traits::GraphicsBackendSelector;

/// The graphics adapter an offscreen renderer runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OffscreenAdapter {
    /// The platform's software adapter: WARP on Windows, else Vulkan's.
    Software,
    /// The adapter a window would get.
    Native,
}

impl OffscreenAdapter {
    /// Opens the engine's device on this adapter, with no surface.
    ///
    /// # Errors
    ///
    /// Fails when the machine has no such adapter, or when it gives no device.
    pub(super) async fn open(self) -> Result<WgpuDevice> {
        let adapter = match self {
            Self::Software => software_adapter().await?,
            Self::Native => {
                let selector = WgpuBackendSelector::new(instance_on);
                let config = BackendSelectionConfig::default();
                let selected = selector.select_backend(&config).await;
                selected.map_err(|e| anyhow!(e))?.adapter.adapter
            }
        };
        let EngineDevice {
            device,
            queue,
            health,
        } = EngineDevice::open(&adapter).await?;
        let device = WgpuDevice::new(device, queue, health);
        device.set_adapter_info(WgpuBackendSelector::adapter_to_info(&adapter));
        // What its VRAM report asks the platform's budget through.
        device.set_adapter_handle(adapter);
        Ok(device)
    }
}

/// Returns the platform's software adapter.
async fn software_adapter() -> Result<wgpu::Adapter> {
    let backend = if cfg!(windows) {
        wgpu::Backends::DX12
    } else {
        wgpu::Backends::VULKAN
    };
    instance_on(backend)
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            compatible_surface: None,
            force_fallback_adapter: true,
        })
        .await
        .map_err(|e| anyhow!("no software adapter: {e}"))
}

/// Creates a wgpu instance on `backends`, for no display.
fn instance_on(backends: wgpu::Backends) -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    // wgpu's own choice depends on the DLLs in the `PATH`: the machine's setup
    // would then change the images, or lose the device.
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    wgpu::Instance::new(descriptor)
}
