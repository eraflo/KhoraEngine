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

//! A uniform buffer per frame in flight, cycled so the CPU writes one while the
//! GPU still reads another.

use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupEntry, BindGroupId, BindGroupLayoutId, BindingResource,
    BufferBinding,
};
use khora_core::renderer::api::frame::MAX_FRAMES_IN_FLIGHT;
use khora_core::renderer::api::resource::buffer::{BufferDescriptor, BufferId, BufferUsage};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::GraphicsDevice;
use std::borrow::Cow;

/// A single slot in the ring buffer, holding a GPU buffer and its associated bind group.
#[derive(Debug)]
struct RingSlot {
    /// The persistent GPU buffer for this slot.
    buffer: BufferId,
    /// The pre-created bind group referencing this slot's buffer.
    bind_group: BindGroupId,
}

/// A uniform buffer and its bind group per frame in flight, cycled frame after frame.
///
/// The frame calls [`advance`](UniformRingBuffer::advance) once, then
/// [`write`](UniformRingBuffer::write): the GPU may still read the previous
/// frame's slot. Nothing is created after [`new`](UniformRingBuffer::new).
///
/// # Example
///
/// ```ignore
/// // During initialization:
/// let ring = UniformRingBuffer::new(device, layout_id, 0, data_size, "Camera")?;
///
/// // Each frame:
/// ring.advance();
/// ring.write(device, bytemuck::bytes_of(&camera_uniforms))?;
/// let bind_group = ring.current_bind_group();
/// render_pass.set_bind_group(0, bind_group);
/// ```
#[derive(Debug)]
pub struct UniformRingBuffer {
    /// The ring buffer slots, one per frame-in-flight.
    slots: Vec<RingSlot>,
    /// The current slot index (cycles `0..MAX_FRAMES_IN_FLIGHT`).
    current_index: usize,
    /// The size of the uniform data in bytes.
    data_size: u64,
    /// Debug label for logging.
    label: &'static str,
}

impl UniformRingBuffer {
    /// Creates the ring: one zeroed buffer of `data_size` bytes and its bind group
    /// per frame in flight ([`MAX_FRAMES_IN_FLIGHT`]).
    ///
    /// Each bind group binds its buffer at `binding` of `layout`.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if a buffer or a bind group is refused; what
    /// was made before it is given back.
    pub fn new(
        device: &dyn GraphicsDevice,
        layout: BindGroupLayoutId,
        binding: u32,
        data_size: u64,
        label: &'static str,
    ) -> Result<Self, ResourceError> {
        let mut slots = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);

        for i in 0..MAX_FRAMES_IN_FLIGHT {
            let buffer_label = match i {
                0 => Cow::Borrowed(label),
                _ => Cow::Owned(format!("{label} [slot {i}]")),
            };

            let buffer = match device.create_buffer(&BufferDescriptor {
                label: Some(buffer_label),
                size: data_size,
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
                mapped_at_creation: false,
            }) {
                Ok(buffer) => buffer,
                Err(error) => {
                    give_back(device, &slots, label);
                    return Err(error);
                }
            };

            let bind_group = match device.create_bind_group(&BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &[BindGroupEntry {
                    binding,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer,
                        offset: 0,
                        size: None,
                    }),
                    _phantom: std::marker::PhantomData,
                }],
            }) {
                Ok(bind_group) => bind_group,
                Err(error) => {
                    if let Err(e) = device.destroy_buffer(buffer) {
                        log::warn!("UniformRingBuffer({label}): Failed to destroy buffer: {e:?}");
                    }
                    give_back(device, &slots, label);
                    return Err(error);
                }
            };

            slots.push(RingSlot { buffer, bind_group });
        }

        Ok(Self {
            slots,
            current_index: 0,
            data_size,
            label,
        })
    }

    /// Moves to the next slot; called once a frame, before the frame writes.
    pub fn advance(&mut self) {
        self.current_index = (self.current_index + 1) % self.slots.len();
    }

    /// Writes `data` into the current slot's buffer.
    ///
    /// `data` must be exactly `data_size` bytes.
    ///
    /// # Panics
    ///
    /// In debug builds, when `data` is not `data_size` bytes.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if the GPU write fails.
    pub fn write(&self, device: &dyn GraphicsDevice, data: &[u8]) -> Result<(), ResourceError> {
        debug_assert_eq!(
            data.len() as u64,
            self.data_size,
            "UniformRingBuffer({}) write size mismatch: expected {}, got {}",
            self.label,
            self.data_size,
            data.len()
        );

        let slot = &self.slots[self.current_index];
        device.write_buffer(slot.buffer, 0, data)
    }

    /// Returns the bind group over the current slot's buffer.
    pub fn current_bind_group(&self) -> &BindGroupId {
        &self.slots[self.current_index].bind_group
    }

    /// Returns the buffer ID for the current slot.
    pub fn current_buffer(&self) -> BufferId {
        self.slots[self.current_index].buffer
    }

    /// Returns the current slot index (for debugging/telemetry).
    pub fn current_slot_index(&self) -> usize {
        self.current_index
    }

    /// Returns the number of slots in the ring buffer.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Returns the data size per slot in bytes.
    pub fn data_size(&self) -> u64 {
        self.data_size
    }

    /// Gives every slot back to the device; the ring is not used after.
    pub fn destroy(&self, device: &dyn GraphicsDevice) {
        for slot in &self.slots {
            if let Err(e) = device.destroy_bind_group(slot.bind_group) {
                log::warn!(
                    "UniformRingBuffer({}): Failed to destroy bind group: {:?}",
                    self.label,
                    e
                );
            }
            if let Err(e) = device.destroy_buffer(slot.buffer) {
                log::warn!(
                    "UniformRingBuffer({}): Failed to destroy buffer: {:?}",
                    self.label,
                    e
                );
            }
        }
    }
}

/// Gives back the slots a ring built before one of its creations was refused.
fn give_back(device: &dyn GraphicsDevice, slots: &[RingSlot], label: &str) {
    for slot in slots {
        if let Err(e) = device.destroy_bind_group(slot.bind_group) {
            log::warn!("UniformRingBuffer({label}): Failed to destroy bind group: {e:?}");
        }
        if let Err(e) = device.destroy_buffer(slot.buffer) {
            log::warn!("UniformRingBuffer({label}): Failed to destroy buffer: {e:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use khora_core::renderer::api::command::{
        BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType,
    };
    use khora_core::renderer::api::util::ShaderStageFlags;
    use khora_testkit::FakeGpu;

    fn create_test_layout(device: &FakeGpu) -> BindGroupLayoutId {
        device
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("test_layout"),
                entries: &[BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStageFlags::VERTEX | ShaderStageFlags::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                }],
            })
            .expect("Failed to create test layout")
    }

    #[test]
    fn test_ring_buffer_creation() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let ring = UniformRingBuffer::new(&device, layout, 0, 256, "Test").unwrap();

        assert_eq!(ring.slot_count(), MAX_FRAMES_IN_FLIGHT);
        assert_eq!(ring.data_size(), 256);
        assert_eq!(ring.current_slot_index(), 0);
    }

    #[test]
    fn test_ring_buffer_advance_cycles() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let mut ring = UniformRingBuffer::new(&device, layout, 0, 64, "Test").unwrap();

        assert_eq!(ring.current_slot_index(), 0);
        ring.advance();
        assert_eq!(ring.current_slot_index(), 1);
        ring.advance();
        assert_eq!(ring.current_slot_index(), 0); // Wraps around
        ring.advance();
        assert_eq!(ring.current_slot_index(), 1);
    }

    #[test]
    fn test_ring_buffer_different_bind_groups_per_slot() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let mut ring = UniformRingBuffer::new(&device, layout, 0, 64, "Test").unwrap();

        let bg0 = *ring.current_bind_group();
        ring.advance();
        let bg1 = *ring.current_bind_group();

        // Each slot should have a distinct bind group
        assert_ne!(bg0, bg1, "Each slot should have a unique bind group");
    }

    #[test]
    fn test_ring_buffer_write() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let ring = UniformRingBuffer::new(&device, layout, 0, 16, "Test").unwrap();

        let data = [0u8; 16];
        let result = ring.write(&device, &data);
        assert!(result.is_ok(), "Write to ring buffer should succeed");
    }

    #[test]
    fn test_ring_buffer_write_after_advance() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let mut ring = UniformRingBuffer::new(&device, layout, 0, 16, "Test").unwrap();

        // Write to slot 0
        let data = [1u8; 16];
        assert!(ring.write(&device, &data).is_ok());

        // Advance and write to slot 1
        ring.advance();
        let data = [2u8; 16];
        assert!(ring.write(&device, &data).is_ok());

        // Advance back to slot 0 and write again
        ring.advance();
        let data = [3u8; 16];
        assert!(ring.write(&device, &data).is_ok());
    }

    #[test]
    fn test_ring_buffer_destroy() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let ring = UniformRingBuffer::new(&device, layout, 0, 64, "Test").unwrap();

        // Should not panic
        ring.destroy(&device);
    }

    #[test]
    fn test_ring_buffer_bind_group_cycles_back() {
        let device = FakeGpu::new();
        let layout = create_test_layout(&device);
        let mut ring = UniformRingBuffer::new(&device, layout, 0, 64, "Test").unwrap();

        let bg_initial = *ring.current_bind_group();

        // Cycle through all slots and back
        for _ in 0..MAX_FRAMES_IN_FLIGHT {
            ring.advance();
        }

        // Should be back to the same slot
        assert_eq!(
            *ring.current_bind_group(),
            bg_initial,
            "After full cycle, should return to initial bind group"
        );
    }
}
