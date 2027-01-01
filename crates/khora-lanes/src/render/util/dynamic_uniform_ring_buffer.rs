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

//! A ring of uniform buffers written many times a frame, each element bound at
//! its own dynamic offset.

use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupEntry, BindGroupId, BindGroupLayoutId, BindingResource,
    BufferBinding,
};
use khora_core::renderer::api::frame::MAX_FRAMES_IN_FLIGHT;
use khora_core::renderer::api::resource::{BufferDescriptor, BufferId, BufferUsage};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::GraphicsDevice;
use std::borrow::Cow;

/// The uniform offset alignment most devices require, in bytes.
pub const MIN_UNIFORM_ALIGNMENT: u32 = 256;

/// The elements a first chunk holds by default.
pub const DEFAULT_MAX_ELEMENTS: u32 = 1000;

/// One buffer of a slot, and the bind group over one element of it.
#[derive(Debug)]
struct BufferChunk {
    buffer: BufferId,
    bind_group: BindGroupId,
    capacity: u32,
    current_offset: u32,
}

/// One frame in flight's chunks; a larger one is added when they are full.
#[derive(Debug)]
struct DynamicRingSlot {
    chunks: Vec<BufferChunk>,
    active_chunk_index: usize,
}

/// A uniform ring written many times a frame, each element bound at its own dynamic offset.
///
/// Each frame in flight has its own chunks. A full chunk is followed by one at
/// least twice as large, kept for the later frames on that slot.
#[derive(Debug)]
pub struct DynamicUniformRingBuffer {
    slots: Vec<DynamicRingSlot>,
    current_index: usize,
    element_size: u32,
    alignment: u32,
    layout: BindGroupLayoutId,
    binding: u32,
    label: &'static str,
}

impl DynamicUniformRingBuffer {
    /// Creates the ring: per frame in flight, one chunk of `max_elements` elements.
    ///
    /// Each element is `element_size` bytes, padded to `alignment`; its bind
    /// group binds one element at `binding` of `layout`.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if a buffer or a bind group is refused; what
    /// was made before it is given back.
    pub fn new(
        device: &dyn GraphicsDevice,
        layout: BindGroupLayoutId,
        binding: u32,
        element_size: u32,
        max_elements: u32,
        alignment: u32,
        label: &'static str,
    ) -> Result<Self, ResourceError> {
        let mut slots = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);

        let aligned_element_size = (element_size + alignment - 1) & !(alignment - 1);
        let initial_capacity = aligned_element_size * max_elements;

        for i in 0..MAX_FRAMES_IN_FLIGHT {
            let buffer_label = match i {
                0 => Cow::Borrowed(label),
                _ => Cow::Owned(format!("{} [slot {}]", label, i)),
            };

            let chunk = match make_chunk(
                device,
                layout,
                binding,
                element_size,
                initial_capacity,
                buffer_label,
                label,
            ) {
                Ok(chunk) => chunk,
                Err(error) => {
                    // The slots made before the refusal are given back.
                    for slot in &slots {
                        destroy_slot(device, slot, label);
                    }
                    return Err(error);
                }
            };
            slots.push(DynamicRingSlot {
                chunks: vec![chunk],
                active_chunk_index: 0,
            });
        }

        Ok(Self {
            slots,
            current_index: 0,
            element_size,
            alignment,
            layout,
            binding,
            label,
        })
    }

    /// Moves to the next frame's slot and empties it.
    pub fn advance(&mut self) {
        self.current_index = (self.current_index + 1) % self.slots.len();
        let slot = &mut self.slots[self.current_index];
        for chunk in &mut slot.chunks {
            chunk.current_offset = 0;
        }
        slot.active_chunk_index = 0;
    }

    /// Writes `data` into the current slot and returns its dynamic offset.
    ///
    /// The offset is into the chunk [`current_bind_group`](Self::current_bind_group)
    /// returns right after the push.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] if a new chunk or the write is refused.
    pub fn push(&mut self, device: &dyn GraphicsDevice, data: &[u8]) -> Result<u32, ResourceError> {
        let aligned_size = (data.len() as u32 + self.alignment - 1) & !(self.alignment - 1);
        let slot = &mut self.slots[self.current_index];

        if slot.chunks[slot.active_chunk_index].current_offset + aligned_size
            > slot.chunks[slot.active_chunk_index].capacity
        {
            let mut chunk_found = false;

            if slot.active_chunk_index + 1 < slot.chunks.len()
                && slot.chunks[slot.active_chunk_index + 1].capacity >= aligned_size
            {
                slot.active_chunk_index += 1;
                chunk_found = true;
            }

            if !chunk_found {
                let current_capacity = slot.chunks[slot.active_chunk_index].capacity;
                let new_capacity = (current_capacity * 2).max(aligned_size * 100);
                let chunk_idx = slot.chunks.len();

                let buffer_label = Cow::Owned(format!(
                    "{} [slot {} chunk {}]",
                    self.label, self.current_index, chunk_idx
                ));
                let chunk = make_chunk(
                    device,
                    self.layout,
                    self.binding,
                    self.element_size,
                    new_capacity,
                    buffer_label,
                    self.label,
                )?;
                slot.chunks.push(chunk);
                slot.active_chunk_index = chunk_idx;
            }
        }

        let chunk = &mut slot.chunks[slot.active_chunk_index];
        let offset = chunk.current_offset;
        device.write_buffer(chunk.buffer, offset as u64, data)?;

        chunk.current_offset += aligned_size;

        Ok(offset)
    }

    /// Returns the bind group of the chunk the last push landed in.
    pub fn current_bind_group(&self) -> &BindGroupId {
        let slot = &self.slots[self.current_index];
        &slot.chunks[slot.active_chunk_index].bind_group
    }

    /// Returns the bytes a ring built by [`new`](Self::new) with these arguments holds.
    ///
    /// That is one chunk of `max_elements` aligned elements per frame in flight.
    pub const fn first_bytes(element_size: u32, max_elements: u32, alignment: u32) -> u64 {
        let aligned = (element_size + alignment - 1) & !(alignment - 1);
        aligned as u64 * max_elements as u64 * MAX_FRAMES_IN_FLIGHT as u64
    }

    /// Returns the bytes every chunk of every slot holds.
    pub fn bytes(&self) -> u64 {
        self.slots
            .iter()
            .flat_map(|slot| &slot.chunks)
            .map(|chunk| u64::from(chunk.capacity))
            .sum()
    }

    /// Returns the current slot index.
    pub fn current_slot_index(&self) -> usize {
        self.current_index
    }

    /// Gives every chunk of every slot back to the device.
    pub fn destroy(&self, device: &dyn GraphicsDevice) {
        for slot in &self.slots {
            destroy_slot(device, slot, self.label);
        }
    }
}

/// Makes one chunk: a uniform buffer of `capacity` bytes and its bind group.
///
/// A refused bind group gives the buffer back, so a refusal leaves nothing behind.
fn make_chunk(
    device: &dyn GraphicsDevice,
    layout: BindGroupLayoutId,
    binding: u32,
    element_size: u32,
    capacity: u32,
    buffer_label: Cow<'static, str>,
    label: &'static str,
) -> Result<BufferChunk, ResourceError> {
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some(buffer_label),
        size: capacity as u64,
        usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        mapped_at_creation: false,
    })?;
    let bind_group = device.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[BindGroupEntry {
            binding,
            resource: BindingResource::Buffer(BufferBinding {
                buffer,
                offset: 0,
                size: std::num::NonZeroU64::new(element_size as u64),
            }),
            _phantom: std::marker::PhantomData,
        }],
    });
    match bind_group {
        Ok(bind_group) => Ok(BufferChunk {
            buffer,
            bind_group,
            capacity,
            current_offset: 0,
        }),
        Err(error) => {
            if let Err(e) = device.destroy_buffer(buffer) {
                log::warn!("DynamicUniformRingBuffer({label}): Failed to destroy buffer: {e:?}");
            }
            Err(error)
        }
    }
}

/// Gives back every chunk of `slot`.
fn destroy_slot(device: &dyn GraphicsDevice, slot: &DynamicRingSlot, label: &str) {
    for chunk in &slot.chunks {
        if let Err(e) = device.destroy_bind_group(chunk.bind_group) {
            log::warn!("DynamicUniformRingBuffer({label}): Failed to destroy bind group: {e:?}");
        }
        if let Err(e) = device.destroy_buffer(chunk.buffer) {
            log::warn!("DynamicUniformRingBuffer({label}): Failed to destroy buffer: {e:?}");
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
    use khora_testkit::{FakeGpu, GpuKind, Write};
    use std::collections::BTreeSet;

    const ELEMENT: u32 = 64;
    const ALIGN: u32 = MIN_UNIFORM_ALIGNMENT;

    fn layout(device: &FakeGpu) -> BindGroupLayoutId {
        device
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("test_layout"),
                entries: &[BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStageFlags::VERTEX,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                }],
            })
            .expect("layout")
    }

    fn ring(device: &FakeGpu, max_elements: u32) -> DynamicUniformRingBuffer {
        let layout = layout(device);
        DynamicUniformRingBuffer::new(device, layout, 0, ELEMENT, max_elements, ALIGN, "Test")
            .expect("ring")
    }

    /// Returns the last write `gpu` received.
    fn last_write(gpu: &FakeGpu) -> Write {
        gpu.writes().pop().expect("at least one write")
    }

    /// Returns the bytes of every buffer `gpu` made.
    fn bytes_made(gpu: &FakeGpu) -> u64 {
        gpu.made_of(GpuKind::Buffer)
            .iter()
            .map(|made| made.size())
            .sum()
    }

    fn element(tag: u8) -> Vec<u8> {
        vec![tag; ELEMENT as usize]
    }

    /// Successive pushes land one aligned stride apart in the same buffer, each
    /// written at the offset it returns.
    #[test]
    fn pushes_land_at_aligned_offsets_in_one_buffer() {
        let device = FakeGpu::new();
        let mut ring = ring(&device, 8);

        let mut offsets = Vec::new();
        let mut targets = BTreeSet::new();
        for tag in 1..=3u8 {
            let offset = ring.push(&device, &element(tag)).expect("push");
            let write = last_write(&device);
            assert_eq!(
                write.offset, offset as u64,
                "bytes written where the offset says"
            );
            assert_eq!(write.data, element(tag));
            offsets.push(offset);
            targets.insert(write.buffer.0);
        }
        assert_eq!(offsets, vec![0, ALIGN, 2 * ALIGN]);
        assert_eq!(targets.len(), 1, "one chunk holds all three");
    }

    /// Each frame in flight writes its own buffer, starting from offset zero;
    /// after a full turn the first slot's buffer is written again from zero.
    #[test]
    fn advance_moves_to_the_next_slot_and_rewinds_it() {
        let device = FakeGpu::new();
        let mut ring = ring(&device, 8);

        ring.push(&device, &element(1)).expect("push");
        ring.push(&device, &element(2)).expect("push");
        let first_slot_buffer = last_write(&device).buffer;

        let mut slot_buffers = vec![first_slot_buffer];
        for step in 1..MAX_FRAMES_IN_FLIGHT {
            ring.advance();
            assert_eq!(ring.current_slot_index(), step);
            let offset = ring.push(&device, &element(3)).expect("push");
            assert_eq!(offset, 0, "a fresh slot starts at offset zero");
            let buffer = last_write(&device).buffer;
            assert!(
                !slot_buffers.contains(&buffer),
                "slot {step} shares a buffer with an earlier slot"
            );
            slot_buffers.push(buffer);
        }

        ring.advance();
        assert_eq!(ring.current_slot_index(), 0, "the ring wraps");
        let offset = ring.push(&device, &element(4)).expect("push");
        assert_eq!(offset, 0, "a reused slot is rewound");
        assert_eq!(last_write(&device).buffer, first_slot_buffer);
    }

    /// Pushing past a chunk's capacity adds a larger chunk with its own bind
    /// group, which the next frame on that slot reuses instead of growing again.
    #[test]
    fn overflow_grows_a_chunk_that_later_frames_reuse() {
        let device = FakeGpu::new();
        let mut ring = ring(&device, 2);
        let created_by_new = device.made_of(GpuKind::Buffer).len();

        ring.push(&device, &element(1)).expect("push");
        ring.push(&device, &element(2)).expect("push");
        let first_chunk = last_write(&device).buffer;
        let first_bind_group = *ring.current_bind_group();

        let offset = ring.push(&device, &element(3)).expect("push");
        let write = last_write(&device);
        let grown_chunk = write.buffer;
        assert_eq!(offset, 0, "a new chunk starts at offset zero");
        assert_eq!(write.offset, 0);
        assert_eq!(write.data, element(3));
        assert_ne!(
            grown_chunk, first_chunk,
            "the third element needs a new chunk"
        );
        let size_of = |buffer: BufferId| {
            let made = device.find(GpuKind::Buffer, buffer.0);
            made.expect("a buffer this GPU made").size()
        };
        assert!(
            size_of(grown_chunk) >= 2 * size_of(first_chunk),
            "the chunk grows at least twofold"
        );
        assert_ne!(
            *ring.current_bind_group(),
            first_bind_group,
            "the new chunk is bound through its own bind group"
        );
        assert_eq!(device.made_of(GpuKind::Buffer).len(), created_by_new + 1);

        // A full turn later the same slot fills the same way.
        for _ in 0..MAX_FRAMES_IN_FLIGHT {
            ring.advance();
        }
        assert_eq!(ring.current_slot_index(), 0);
        for tag in 4..=6u8 {
            ring.push(&device, &element(tag)).expect("push");
        }
        assert_eq!(
            last_write(&device).buffer,
            grown_chunk,
            "the grown chunk is reused"
        );
        assert_eq!(
            device.made_of(GpuKind::Buffer).len(),
            created_by_new + 1,
            "no chunk allocated for a frame that fits"
        );
    }

    /// Destroying the ring releases every buffer and bind group it created,
    /// grown chunks included.
    #[test]
    fn destroy_releases_every_chunk() {
        let device = FakeGpu::new();
        let mut ring = ring(&device, 1);
        ring.push(&device, &element(1)).expect("push");
        ring.push(&device, &element(2)).expect("push");

        ring.destroy(&device);

        for kind in [GpuKind::Buffer, GpuKind::BindGroup] {
            let made = device.made_of(kind);
            let created: BTreeSet<usize> = made.iter().map(|made| made.id).collect();
            let destroyed: BTreeSet<usize> = device.destroyed_of(kind).into_iter().collect();
            assert_eq!(destroyed, created, "{kind:?}");
        }
    }

    /// A new ring holds what `first_bytes` says, and its bytes follow every
    /// chunk it grows.
    #[test]
    fn bytes_count_every_chunk_of_every_slot() {
        let device = FakeGpu::new();
        let mut ring = ring(&device, 2);
        let first = DynamicUniformRingBuffer::first_bytes(ELEMENT, 2, ALIGN);
        assert_eq!(ring.bytes(), first);
        let made = bytes_made(&device);
        assert_eq!(
            ring.bytes(),
            made,
            "the bytes are the buffers the ring made"
        );

        for tag in 1..=3u8 {
            ring.push(&device, &element(tag)).expect("push");
        }
        let grown = bytes_made(&device);
        assert!(grown > made, "the ring grew a chunk");
        assert_eq!(ring.bytes(), grown);
    }
}
