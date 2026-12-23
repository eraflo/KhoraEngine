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

//! One test at a time owns a GPU device, on one backend: a test holds
//! [`exclusive_gpu`] for as long as its device is alive, as [`Gpu`] does.

use crate::graphics::wgpu::device::WgpuDevice;
use crate::graphics::wgpu::resilience::GpuHealth;
use khora_core::sync::LockExt;
use std::sync::{Arc, Mutex, MutexGuard};

// Several devices driven at once crash the Khronos Vulkan validation layer
// (SDK 1.3.283, Windows, in `SetDebugUtilsObjectNameEXT`). One device per
// process holds, as in the engine, however many threads drive it.
static GPU: Mutex<()> = Mutex::new(());

/// The device under test with the errors wgpu reported on it, holding the
/// process's turn on the GPU; `None` (logged) without any adapter.
pub(crate) struct Gpu {
    pub(crate) device: WgpuDevice,
    errors: Arc<Mutex<Vec<String>>>,
    _turn: MutexGuard<'static, ()>,
}

impl Gpu {
    /// Makes a device of its own for `test`, or `None` (logged) without any adapter.
    pub(crate) fn new(test: &str) -> Option<Self> {
        let turn = exclusive_gpu();
        let Some(adapter) = test_adapter() else {
            log::warn!("{test}: no wgpu adapter, skipped");
            return None;
        };
        let (device, queue) =
            match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some(test),
                required_features: wgpu::Features::empty(),
                required_limits: adapter.limits(),
                experimental_features: wgpu::ExperimentalFeatures::default(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })) {
                Ok(pair) => pair,
                Err(e) => {
                    log::warn!("{test}: no device ({e}), skipped");
                    return None;
                }
            };
        let errors = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&errors);
        device.on_uncaptured_error(Arc::new(move |e| {
            if let Ok(mut errors) = sink.lock() {
                errors.push(format!("{e:?}"));
            }
        }));
        Some(Self {
            device: WgpuDevice::new(device, queue, Arc::new(GpuHealth::default())),
            errors,
            _turn: turn,
        })
    }

    /// The validation and internal errors wgpu reported, if any.
    pub(crate) fn reported_errors(&self) -> Vec<String> {
        self.errors
            .lock()
            .map(|errors| errors.clone())
            .unwrap_or_else(|_| vec!["the error list was poisoned".to_owned()])
    }
}

/// The process's turn on the GPU, held until dropped. A test that panicked
/// while holding it gives it back as it unwinds: the turn is still good.
pub(crate) fn exclusive_gpu() -> MutexGuard<'static, ()> {
    GPU.lock_recovered()
}

/// The backend a GPU test runs on: the platform's own.
const NATIVE: wgpu::Backends = if cfg!(target_os = "macos") {
    wgpu::Backends::METAL
} else {
    wgpu::Backends::VULKAN
};

/// An adapter for a GPU test, or `None` without any: the platform's own
/// backend (Vulkan; Metal on macOS), its software adapter, else WARP on DX12.
///
/// Each instance asks for one backend. An instance on every backend loads
/// drivers no test uses — the D3D12 debug layer, the OpenGL driver — and,
/// with several test processes driving the GPU at once, one of them crashes
/// the process as it exits, after its tests passed (`0xc0000409`).
pub(crate) fn test_adapter() -> Option<wgpu::Adapter> {
    let request = |backends: wgpu::Backends, force_fallback_adapter: bool| {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends;
        let instance = wgpu::Instance::new(descriptor);
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            compatible_surface: None,
            force_fallback_adapter,
        }))
        .ok()
    };
    request(NATIVE, false)
        .or_else(|| request(NATIVE, true))
        .or_else(|| request(wgpu::Backends::DX12, true))
}
