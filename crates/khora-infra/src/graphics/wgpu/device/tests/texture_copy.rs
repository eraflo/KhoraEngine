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

//! A copy between two textures recorded through the device's encoder, on a
//! real adapter: the region read lands at the destination's origin, and
//! nothing else of the destination changes. Without any adapter the test logs
//! why and returns.

use std::borrow::Cow;
use std::sync::{mpsc, Arc, Mutex};

use khora_core::math::{Extent3D, Origin3D};
use khora_core::renderer::api::resource::{
    SampleCount, TextureDescriptor, TextureDimension, TextureFormat, TextureId, TextureUsage,
};
use khora_core::renderer::GraphicsDevice;

use super::super::WgpuDevice;
use crate::graphics::wgpu::resilience::GpuHealth;

/// The side of every texture [`Gpu::texture`] makes.
pub(super) const SIDE: u32 = 8;
/// A copy's rows are laid out at a multiple of this many bytes.
const ROW_ALIGNMENT: u32 = 256;

/// The device under test with the errors wgpu reported on it, holding the
/// process's turn on the GPU; `None` (logged) without any adapter.
pub(super) struct Gpu {
    pub(super) device: WgpuDevice,
    errors: Arc<Mutex<Vec<String>>>,
    _turn: std::sync::MutexGuard<'static, ()>,
}

impl Gpu {
    /// Makes a device of its own for `test`, or `None` (logged) without any adapter.
    pub(super) fn new(test: &str) -> Option<Self> {
        let turn = crate::graphics::wgpu::tests::gpu::exclusive_gpu();
        let Some(adapter) = crate::graphics::wgpu::tests::gpu::test_adapter() else {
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

    /// Makes an RGBA8 texture of [`SIDE`] pixels holding `texel(x, y)` at each texel.
    pub(super) fn texture(
        &self,
        usage: TextureUsage,
        texel: impl Fn(u32, u32) -> [u8; 4],
    ) -> TextureId {
        let size = Extent3D {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        };
        let texture = self
            .device
            .create_texture(&TextureDescriptor {
                label: Some(Cow::Borrowed("texture copy test")),
                size,
                mip_level_count: 1,
                sample_count: SampleCount::X1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage,
                view_formats: Cow::Borrowed(&[]),
            })
            .expect("the device makes the texture");
        let texels: Vec<u8> = (0..SIDE)
            .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
            .flat_map(|(x, y)| texel(x, y))
            .collect();
        self.device
            .write_texture(texture, &texels, Some(SIDE * 4), Origin3D::default(), size)
            .expect("the device fills the texture");
        texture
    }

    /// Reads every texel of `texture` back, row after row.
    pub(super) fn read(&self, texture: TextureId) -> Vec<[u8; 4]> {
        let wgpu_texture = self
            .device
            .get_wgpu_texture(texture)
            .expect("the device holds the texture");
        let device = self.device.wgpu_device();
        let padded_row = (4 * SIDE).div_ceil(ROW_ALIGNMENT) * ROW_ALIGNMENT;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("texture copy readback"),
            size: u64::from(padded_row * SIDE),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("texture copy readback"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &wgpu_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(SIDE),
                },
            },
            wgpu::Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: 1,
            },
        );
        self.device.wgpu_queue().submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device finishes the readback");
        receiver
            .recv()
            .expect("the map callback runs")
            .expect("the readback maps");
        let texels = {
            let bytes = readback.slice(..).get_mapped_range();
            (0..SIDE)
                .flat_map(|row| {
                    let start = (row * padded_row) as usize;
                    bytes[start..start + (4 * SIDE) as usize]
                        .as_chunks::<4>()
                        .0
                        .to_vec()
                })
                .collect()
        };
        readback.unmap();
        texels
    }

    /// The validation and internal errors wgpu reported, if any.
    pub(super) fn reported_errors(&self) -> Vec<String> {
        self.errors
            .lock()
            .map(|errors| errors.clone())
            .unwrap_or_else(|_| vec!["the error list was poisoned".to_owned()])
    }
}

/// The texel the source holds at `(x, y)`: each one of its own.
fn source_texel(x: u32, y: u32) -> [u8; 4] {
    [(x * 16) as u8, (y * 16) as u8, 7, 255]
}

/// **A copy between two textures lands the region at the destination's origin.**
///
/// A 3×2 region of the source, from `(2, 1)`, is copied to `(4, 5)` in a
/// cleared destination, through the device's encoder, then submitted: each
/// texel of the region holds the source's, every other texel stays clear, and
/// wgpu reports nothing.
#[test]
fn copy_texture_to_texture_copies_the_region() {
    let Some(gpu) = Gpu::new("copy_texture_to_texture_copies_the_region") else {
        return;
    };
    let source = gpu.texture(
        TextureUsage::COPY_SRC | TextureUsage::COPY_DST,
        source_texel,
    );
    let destination = gpu.texture(TextureUsage::COPY_SRC | TextureUsage::COPY_DST, |_, _| {
        [0; 4]
    });
    let (from, to) = (Origin3D { x: 2, y: 1, z: 0 }, Origin3D { x: 4, y: 5, z: 0 });
    let size = Extent3D {
        width: 3,
        height: 2,
        depth_or_array_layers: 1,
    };

    let mut encoder = gpu.device.create_command_encoder(Some("texture copy test"));
    encoder.copy_texture_to_texture(source, from, destination, to, size);
    let buffer = encoder.finish().expect("the encoder finishes");
    gpu.device.submit_command_buffer(buffer);

    let texels = gpu.read(destination);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let inside =
                (to.x..to.x + size.width).contains(&x) && (to.y..to.y + size.height).contains(&y);
            let expected = if inside {
                source_texel(x - to.x + from.x, y - to.y + from.y)
            } else {
                [0; 4]
            };
            assert_eq!(
                texels[(y * SIDE + x) as usize],
                expected,
                "the destination's texel at ({x}, {y})"
            );
        }
    }
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}
