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

//! The concrete, WGPU-based implementation of the `RenderSystem` trait.

use crate::graphics::wgpu::backend::{SelectedAdapter, WgpuBackendSelector};
use crate::graphics::wgpu::device::WgpuDevice;
use crate::graphics::wgpu::graphics_context::WgpuGraphicsContext;
use crate::graphics::wgpu::profiler::WgpuTimestampProfiler;
use crate::graphics::wgpu::resilience::{
    classify_acquire, surface_is_renderable, AcquireAction, SurfaceAcquireStatus,
};
use khora_core::platform::window::KhoraWindowHandle;
use khora_core::renderer::api::device::{BackendSelectionConfig, RenderStats};
use khora_core::renderer::traits::{GpuProfiler, GraphicsBackendSelector};
use khora_core::renderer::RenderError;
use khora_core::telemetry::ResourceMonitor;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use swapchain_target::SwapchainTarget;
use viewport_target::ViewportTarget;
use winit::dpi::PhysicalSize;

mod viewport;

mod overlay;

mod render_system;

mod resize_debounce;

mod swapchain_target;

mod viewport_target;

/// The wgpu [`RenderSystem`](khora_core::renderer::traits::RenderSystem).
///
/// Owns the graphics context, the device, the GPU profiler, the depth and
/// viewport targets, and the debounced resizes of the window and the viewport.
pub struct WgpuRenderSystem {
    /// The window: its size, its depth and the frame acquired.
    ///
    /// Declared before the context, so dropped first: the surface cannot go
    /// while one of its frames is held.
    swapchain: SwapchainTarget,
    graphics_context_shared: Option<Arc<Mutex<WgpuGraphicsContext>>>,
    wgpu_device: Option<Arc<WgpuDevice>>,
    last_frame_stats: RenderStats,
    gpu_profiler: Option<Box<dyn GpuProfiler>>,
    /// The editor viewport, empty until it is created.
    viewport: ViewportTarget,
    /// When true, `begin_frame` returns viewport targets instead of the swapchain
    /// and the engine skips its own present (caller manages the viewport).
    render_to_viewport: bool,
}

impl fmt::Debug for WgpuRenderSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgpuRenderSystem")
            .field("graphics_context_shared", &self.graphics_context_shared)
            .field("wgpu_device", &self.wgpu_device)
            .field("wanted_size", &self.swapchain.wanted())
            .field("last_frame_stats", &self.last_frame_stats)
            .field(
                "gpu_profiler",
                &self.gpu_profiler.as_ref().map(|_| "GpuProfiler(...)"),
            )
            .finish()
    }
}

impl Default for WgpuRenderSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl WgpuRenderSystem {
    /// Creates a new, uninitialized `WgpuRenderSystem`.
    ///
    /// The system is not usable until [`RenderSystem::init`](khora_core::renderer::traits::RenderSystem::init) is called.
    pub fn new() -> Self {
        log::info!("WgpuRenderSystem created (uninitialized).");
        Self {
            graphics_context_shared: None,
            wgpu_device: None,
            last_frame_stats: RenderStats::default(),
            gpu_profiler: None,
            swapchain: SwapchainTarget::default(),
            viewport: ViewportTarget::default(),
            render_to_viewport: false,
        }
    }

    async fn initialize(
        &mut self,
        window_handle: KhoraWindowHandle,
        window_size: PhysicalSize<u32>,
    ) -> Result<Vec<Arc<dyn ResourceMonitor>>, RenderError> {
        if self.graphics_context_shared.is_some() {
            return Err(RenderError::InitializationFailed(
                "WgpuRenderSystem is already initialized.".to_string(),
            ));
        }
        log::info!("WgpuRenderSystem: Initializing...");

        // wgpu validates a surface against the display handle its instance was
        // given, and the window's `Arc` is that handle. The surface and the
        // device come from the instance the adapter was found on.
        let display = window_handle.clone();
        let backend_selector = WgpuBackendSelector::new(move |backends| {
            let mut descriptor =
                wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display.clone()));
            descriptor.backends = backends;
            wgpu::Instance::new(descriptor)
        });
        let selection_config = BackendSelectionConfig::default();

        let selection_result = backend_selector
            .select_backend(&selection_config)
            .await
            .map_err(|e| RenderError::InitializationFailed(e.to_string()))?;
        let SelectedAdapter { instance, adapter } = selection_result.adapter;

        let context = WgpuGraphicsContext::new(&instance, window_handle, adapter, window_size)
            .await
            .map_err(|e| RenderError::InitializationFailed(e.to_string()))?;

        let (width, height) = context.get_size();
        self.swapchain.want((width, height));
        let context_arc = Arc::new(Mutex::new(context));
        self.graphics_context_shared = Some(context_arc.clone());

        log::info!("WgpuRenderSystem: GraphicsContext created with size: {width}x{height}");

        let graphics_device = match context_arc.lock() {
            Ok(gc) => {
                let device =
                    WgpuDevice::new(gc.device.clone(), gc.queue.clone(), Arc::clone(&gc.health));
                device.set_adapter_info(adapter_info_of(&gc));
                // What its VRAM report asks the platform's budget through.
                device.set_adapter_handle(gc.adapter.clone());
                describe_surface(&device, &gc);
                device
            }
            Err(_) => {
                return Err(RenderError::InitializationFailed(
                    "the graphics context's mutex is poisoned".to_owned(),
                ))
            }
        };
        let device_arc = Arc::new(graphics_device);
        self.wgpu_device = Some(device_arc.clone());

        if let Ok(gc_guard) = context_arc.lock() {
            if WgpuTimestampProfiler::feature_available(gc_guard.active_device_features) {
                if let Some(mut profiler) = WgpuTimestampProfiler::new(&gc_guard.device) {
                    let period = gc_guard.queue.get_timestamp_period();
                    profiler.set_timestamp_period(period);
                    self.gpu_profiler = Some(Box::new(profiler));
                }
            } else {
                log::info!("GPU timestamp feature not available; instrumentation disabled.");
            }
        }

        let vram_monitor = device_arc as Arc<dyn ResourceMonitor>;
        let created_monitors: Vec<Arc<dyn ResourceMonitor>> = vec![vram_monitor];

        self.rebuild_depth()?;

        Ok(created_monitors)
    }

    /// Reconfigures the surface and its depth texture once the window's size has settled.
    ///
    /// Called at the start of a frame, before the swapchain is acquired.
    fn settle_swapchain_size(&mut self, gc: &Arc<Mutex<WgpuGraphicsContext>>) {
        let configured = match gc.lock() {
            Ok(gc) => (gc.surface_config.width, gc.surface_config.height),
            Err(_) => return,
        };
        let Some((width, height)) = self.swapchain.settle(configured, Instant::now()) else {
            return;
        };
        match gc.lock() {
            Ok(mut gc) => {
                gc.resize(width, height);
                if let Some(device) = &self.wgpu_device {
                    describe_surface(device, &gc);
                }
            }
            Err(_) => return,
        }
        log::info!("Surface configured to {width}x{height}");
        if let Err(e) = self.rebuild_depth() {
            log::warn!("Failed to recreate depth texture after resize: {e:?}");
        }
    }

    /// Rebuilds the depth texture at the window's size.
    fn rebuild_depth(&mut self) -> Result<(), RenderError> {
        let device = self.wgpu_device.as_ref().ok_or_else(|| {
            RenderError::InitializationFailed("WGPU device not initialized".to_string())
        })?;
        self.swapchain.rebuild_depth(device)
    }

    /// Returns the longest side a render target may have on this device.
    fn max_target_side(&self) -> u32 {
        (self.graphics_context_shared.as_ref())
            .and_then(|gc| gc.lock().ok())
            .map(|gc| gc.device.limits().max_texture_dimension_2d)
            .unwrap_or(wgpu::Limits::downlevel_defaults().max_texture_dimension_2d)
    }

    /// Returns a fatal, non-panicking error once the device was lost or ran out of memory.
    ///
    /// Checked before any submission, so the host can tear down cleanly.
    /// See the book: concepts/rendering.md, "Device-loss resilience".
    fn check_device_health(&self) -> Result<(), RenderError> {
        let Some(device) = self.wgpu_device.as_ref() else {
            return Ok(());
        };
        if device.is_device_out_of_memory() {
            return Err(RenderError::DeviceOutOfMemory(
                "device reported out-of-memory via wgpu error callback".to_string(),
            ));
        }
        if device.is_device_lost() {
            return Err(RenderError::DeviceLost);
        }
        Ok(())
    }

    /// Acquires the swapchain texture; `Ok(None)` means skip this frame, not an error.
    ///
    /// Each outcome is decided by [`classify_acquire`]; a lost surface is
    /// reconfigured and acquired once more within the frame.
    /// See the book: concepts/rendering.md, "Device-loss resilience".
    ///
    /// # Errors
    ///
    /// A non-fatal [`RenderError::SurfaceAcquisitionFailed`] on a validation
    /// error or an outcome wgpu adds later; [`RenderError::Internal`] when the
    /// graphics context's lock is poisoned.
    fn acquire_surface_texture(
        &mut self,
        gc: &Arc<Mutex<WgpuGraphicsContext>>,
    ) -> Result<Option<wgpu::SurfaceTexture>, RenderError> {
        let (width, height) = self.swapchain.wanted();
        // A zero-size (minimized) window has no renderable surface. Skip the
        // frame silently rather than churning reconfigure/acquire every tick.
        if !surface_is_renderable(width, height) {
            log::debug!(
                "WgpuRenderSystem: surface not renderable ({width}x{height}); skipping frame."
            );
            return Ok(None);
        }

        // Bounded retry: at most one in-frame reconfigure for a lost/outdated
        // surface, then a single re-acquire. Avoids any unbounded spin.
        let max_attempts = 2;
        for attempt in 0..max_attempts {
            let mut gc_guard = gc
                .lock()
                .map_err(|_| RenderError::Internal("graphics context lock poisoned".into()))?;

            let (status, texture) = match gc_guard.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t)
                | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                    (SurfaceAcquireStatus::Usable, Some(t))
                }
                wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                    (SurfaceAcquireStatus::LostOrOutdated, None)
                }
                wgpu::CurrentSurfaceTexture::Timeout => (SurfaceAcquireStatus::Timeout, None),
                wgpu::CurrentSurfaceTexture::Occluded => (SurfaceAcquireStatus::Occluded, None),
                wgpu::CurrentSurfaceTexture::Validation => (SurfaceAcquireStatus::Validation, None),
                // A status a later wgpu adds is a non-fatal hiccup, not a build break.
                #[allow(unreachable_patterns)]
                _ => (SurfaceAcquireStatus::Unknown, None),
            };

            let has_valid_size = surface_is_renderable(width, height);
            match classify_acquire(status, has_valid_size) {
                AcquireAction::Proceed => {
                    // `texture` is `Some` exactly for the `Usable` status.
                    return Ok(texture);
                }
                AcquireAction::ReconfigureAndRetry => {
                    log::warn!(
                        "WgpuRenderSystem: surface lost/outdated; reconfiguring to {width}x{height} (attempt {}).",
                        attempt + 1
                    );
                    let size_changes = (
                        gc_guard.surface_config.width,
                        gc_guard.surface_config.height,
                    ) != (width, height);
                    gc_guard.resize(width, height);
                    if let Some(device) = &self.wgpu_device {
                        describe_surface(device, &gc_guard);
                    }
                    drop(gc_guard);
                    // The depth attachment must match the surface it is drawn
                    // with — rebuilt only when the size moved, not on every
                    // reconfigure of a surface that keeps reporting outdated.
                    if size_changes {
                        if let Err(e) = self.rebuild_depth() {
                            log::warn!("Failed to recreate depth texture after reconfigure: {e:?}");
                        }
                    }
                    // Loop to re-acquire on the next iteration.
                    continue;
                }
                AcquireAction::SkipFrame => {
                    log::debug!(
                        "WgpuRenderSystem: acquire status {:?} — skipping frame.",
                        status
                    );
                    return Ok(None);
                }
                AcquireAction::NonFatalError => {
                    log::error!(
                        "WgpuRenderSystem: non-fatal surface acquire failure ({:?}).",
                        status
                    );
                    return Err(RenderError::SurfaceAcquisitionFailed(format!("{status:?}")));
                }
            }
        }

        // Exhausted the in-frame reconfigure budget without a usable texture.
        // Skip this frame; the next frame retries from a freshly configured
        // surface rather than erroring out.
        log::warn!(
            "WgpuRenderSystem: surface still unavailable after {} acquire attempts; skipping frame.",
            max_attempts
        );
        Ok(None)
    }
}

/// Tells `device` the surface `gc` is configured to: its format and size.
fn describe_surface(device: &WgpuDevice, gc: &WgpuGraphicsContext) {
    device.set_surface_format(
        crate::graphics::wgpu::conversions::from_wgpu_texture_format(gc.surface_config.format),
        (gc.surface_config.width, gc.surface_config.height),
    );
}

/// Returns the engine's description of the adapter `gc` runs on.
fn adapter_info_of(
    gc: &WgpuGraphicsContext,
) -> khora_core::renderer::api::device::GraphicsAdapterInfo {
    use khora_core::renderer::api::device::{
        GraphicsAdapterInfo, GraphicsBackendType, RendererDeviceType,
    };
    GraphicsAdapterInfo {
        name: gc.adapter_name.clone(),
        backend_type: match gc.adapter_backend {
            wgpu::Backend::Vulkan => GraphicsBackendType::Vulkan,
            wgpu::Backend::Metal => GraphicsBackendType::Metal,
            wgpu::Backend::Dx12 => GraphicsBackendType::Dx12,
            wgpu::Backend::Gl => GraphicsBackendType::OpenGL,
            wgpu::Backend::BrowserWebGpu => GraphicsBackendType::WebGpu,
            wgpu::Backend::Noop => GraphicsBackendType::Unknown,
        },
        device_type: match gc.adapter_device_type {
            wgpu::DeviceType::IntegratedGpu => RendererDeviceType::IntegratedGpu,
            wgpu::DeviceType::DiscreteGpu => RendererDeviceType::DiscreteGpu,
            wgpu::DeviceType::VirtualGpu => RendererDeviceType::VirtualGpu,
            wgpu::DeviceType::Cpu => RendererDeviceType::Cpu,
            _ => RendererDeviceType::Unknown,
        },
    }
}

#[cfg(test)]
mod tests;
