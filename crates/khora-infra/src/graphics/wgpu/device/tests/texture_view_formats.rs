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

//! A texture uploaded once in a linear format and read through a view in its
//! sRGB counterpart, on a real adapter: the device makes it whole, or refuses
//! it, on every backend the engine may select. Without the adapter a test asks
//! for, it logs why and returns.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use khora_core::math::Extent3D;
use khora_core::renderer::api::resource::{
    ImageAspect, SampleCount, TextureDescriptor, TextureDimension, TextureFormat, TextureUsage,
    TextureViewDescriptor,
};
use khora_core::renderer::GraphicsDevice;

use super::super::WgpuDevice;
use crate::graphics::wgpu::resilience::GpuHealth;

/// The device under test on one backend, with the errors wgpu reported on it,
/// holding the process's turn on the GPU.
struct OnBackend {
    device: WgpuDevice,
    errors: Arc<Mutex<Vec<String>>>,
    _turn: std::sync::MutexGuard<'static, ()>,
}

impl OnBackend {
    /// Makes a device on `backends` for `test`, or `None` (logged) without such an adapter.
    fn new(test: &str, backends: wgpu::Backends) -> Option<Self> {
        let turn = crate::graphics::wgpu::tests::gpu::exclusive_gpu();
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends;
        descriptor.flags = wgpu::InstanceFlags::empty();
        let instance = wgpu::Instance::new(descriptor);
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::default(),
                compatible_surface: None,
                force_fallback_adapter: false,
            }))
        else {
            log::warn!("{test}: no {backends:?} adapter, skipped");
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
                    log::warn!("{test}: no {backends:?} device ({e}), skipped");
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

    /// Uploads a 4 × 4 `Rgba8Unorm` texture its views may read as
    /// `Rgba8UnormSrgb`, and makes that view; returns whether the device
    /// refused either.
    fn linear_texture_read_as_srgb(&self) -> bool {
        let size = Extent3D {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&TextureDescriptor {
            label: Some(Cow::Borrowed("texture")),
            size,
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            view_formats: Cow::Owned(vec![TextureFormat::Rgba8UnormSrgb]),
        });
        let Ok(texture) = texture else {
            return true;
        };
        if self
            .device
            .write_texture(
                texture,
                &[255; 4 * 4 * 4],
                Some(4 * 4),
                Default::default(),
                size,
            )
            .is_err()
        {
            return true;
        }
        self.device
            .create_texture_view(
                texture,
                &TextureViewDescriptor {
                    label: Some(Cow::Borrowed("texture_view")),
                    format: Some(TextureFormat::Rgba8UnormSrgb),
                    dimension: None,
                    aspect: ImageAspect::All,
                    base_mip_level: 0,
                    mip_level_count: None,
                    base_array_layer: 0,
                    array_layer_count: None,
                },
            )
            .is_err()
    }

    /// The errors wgpu reported so far.
    fn errors(&self) -> Vec<String> {
        self.errors.lock().map(|e| e.clone()).unwrap_or_default()
    }
}

/// Returns an adapter on `backends` and a device made on it, its errors
/// swallowed, or `None` without such an adapter.
fn adapter_and_device(backends: wgpu::Backends) -> Option<(wgpu::Adapter, WgpuDevice)> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    descriptor.flags = wgpu::InstanceFlags::empty();
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("view_format_answer"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        experimental_features: wgpu::ExperimentalFeatures::default(),
        memory_hints: wgpu::MemoryHints::default(),
        trace: wgpu::Trace::Off,
    }))
    .ok()?;
    device.on_uncaptured_error(Arc::new(|_| {}));
    let device = WgpuDevice::new(device, queue, Arc::new(GpuHealth::default()));
    Some((adapter, device))
}

/// Returns whether `device` makes a 4 × 4 `Rgba8Unorm` texture its views may read as `Rgba8UnormSrgb`.
fn makes_a_texture_viewable_as_srgb(device: &WgpuDevice) -> bool {
    device
        .create_texture(&TextureDescriptor {
            label: Some(Cow::Borrowed("texture")),
            size: Extent3D {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            view_formats: Cow::Owned(vec![TextureFormat::Rgba8UnormSrgb]),
        })
        .is_ok()
}

/// **A linear texture read through an sRGB view is made whole on the native backend.**
///
/// One upload serves a material's colour and data slots only if the device
/// takes the sRGB format among the texture's view formats.
#[test]
fn a_linear_texture_read_through_an_srgb_view_is_made_whole_on_the_native_backend() {
    let native = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let test = "a_linear_texture_read_through_an_srgb_view_is_made_whole_on_the_native_backend";
    let Some(gpu) = OnBackend::new(test, native) else {
        return;
    };

    let refused = gpu.linear_texture_read_as_srgb();

    assert!(!refused, "the device refused the texture or its sRGB view");
    assert_eq!(gpu.errors(), Vec::<String>::new(), "wgpu reported errors");
}

/// **On OpenGL, a linear texture read through an sRGB view is made whole or refused.**
///
/// OpenGL takes no view format besides a texture's own. The device either
/// makes the pair valid or says it cannot; it never hands back a texture
/// wgpu marked invalid, which every material binding it would then sample.
#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd"
))]
#[test]
fn on_opengl_a_linear_texture_read_through_an_srgb_view_is_made_whole_or_refused() {
    let test = "on_opengl_a_linear_texture_read_through_an_srgb_view_is_made_whole_or_refused";
    let Some(gpu) = OnBackend::new(test, wgpu::Backends::GL) else {
        return;
    };

    let refused = gpu.linear_texture_read_as_srgb();

    let errors = gpu.errors();
    assert!(
        refused || errors.is_empty(),
        "the device handed back a texture and view wgpu refused: {errors:#?}"
    );
}

/// **A device says the same about view formats before and after it is given its adapter, and does what it says.**
///
/// A texture's base copy and the sRGB form derived from it may be made on
/// either side of that moment: a base made without the sRGB view format must
/// never be read through an sRGB view. Each backend the engine may select is
/// tried; one without an adapter here is passed over.
#[test]
fn a_device_says_the_same_about_view_formats_once_given_its_adapter_and_does_it() {
    let _turn = crate::graphics::wgpu::tests::gpu::exclusive_gpu();
    let mut tried = 0;
    for backends in [
        wgpu::Backends::VULKAN,
        wgpu::Backends::METAL,
        wgpu::Backends::DX12,
        wgpu::Backends::GL,
    ] {
        let Some((adapter, device)) = adapter_and_device(backends) else {
            continue;
        };
        tried += 1;
        let before = device.caps().view_formats;
        device.set_adapter_handle(adapter);
        let after = device.caps().view_formats;

        assert_eq!(
            before, after,
            "{backends:?}: the answer changed once the adapter was given"
        );
        assert_eq!(
            makes_a_texture_viewable_as_srgb(&device),
            after,
            "{backends:?}: the device does not do what its caps say"
        );
    }
    log::info!("view formats checked on {tried} backends");
}
