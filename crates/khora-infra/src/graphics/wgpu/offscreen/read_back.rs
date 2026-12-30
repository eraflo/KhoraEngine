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

//! The pixels of a texture, copied from the GPU to the host.

use crate::graphics::wgpu::device::WgpuDevice;
use khora_core::renderer::RenderError;
use std::sync::mpsc;

/// The bytes of one RGBA8 pixel.
const PIXEL_BYTES: u32 = 4;

/// Copies `texture`, an RGBA8 one with `COPY_SRC`, out of the GPU: its rows from the top, without padding.
///
/// Waits until the GPU has done everything submitted before.
///
/// # Errors
///
/// The device's fatal error once it is lost or out of memory;
/// [`RenderError::RenderingFailed`] once it has refused a command, for the image
/// may miss a part; [`RenderError::Internal`] when the copy cannot be read.
pub(super) fn read_pixels(
    device: &WgpuDevice,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, RenderError> {
    let failed = |why: String| RenderError::Internal(format!("reading the pixels back: {why}"));
    let row = texture.width() * PIXEL_BYTES;
    // A texture is copied out by rows of 256 bytes at least.
    let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let gpu = device.wgpu_device();
    let buffer = gpu.create_buffer(&wgpu::BufferDescriptor {
        label: Some("offscreen_read_back"),
        size: u64::from(padded_row) * u64::from(texture.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("offscreen_read_back"),
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    device.wgpu_queue().submit([encoder.finish()]);

    let (sender, receiver) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |mapped| {
        let _ = sender.send(mapped);
    });
    let polled = gpu.poll(wgpu::PollType::wait_indefinitely());
    // A device lost since its last use is known only once polled.
    device.check_health()?;
    device.check_nothing_refused()?;
    polled.map_err(|e| failed(e.to_string()))?;
    receiver
        .recv()
        .map_err(|e| failed(e.to_string()))?
        .map_err(|e| failed(e.to_string()))?;

    let bytes = buffer.get_mapped_range(..);
    let rows = bytes.chunks_exact(padded_row as usize);
    Ok(rows
        .flat_map(|padded| &padded[..row as usize])
        .copied()
        .collect())
}
