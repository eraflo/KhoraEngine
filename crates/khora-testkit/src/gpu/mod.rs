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

//! A graphics device without a GPU: it numbers what it makes, notes what it is
//! asked, and refuses what a test tells it to.

mod ask;
mod device;
mod encoder;
mod event;
mod object;
mod pass;

use std::collections::HashSet;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::gpu::DeviceCaps;
use khora_core::renderer::api::command::{BindGroupId, CommandBufferId};
use khora_core::renderer::api::resource::{BufferId, TextureFormat};
use khora_core::renderer::error::ResourceError;
use khora_core::sync::LockExt;

pub use ask::Ask;
pub use event::{Event, Made, TextureCopy, Upload, Write};
pub use object::{BoundResource, GpuKind, GpuObject, LANE_OWNED};
pub use pass::{Attachment, Draw, RecordedPass, SetBindGroup, Start};

/// A graphics device that records what it is asked, in order, and can refuse it.
///
/// It makes whatever it is asked to and numbers it from 1, whatever the kind.
/// As a real device, it refuses to destroy or rebuild what it does not hold, to
/// build a pipeline from a module it does not hold, to use what was destroyed,
/// to write past the end of a buffer, and to make a texture with view formats
/// when its caps have none. An id it never handed out is used as if it held it.
///
/// A command returns nothing to refuse with, and a real device drops one on a
/// destroyed object with a warning: here it panics, naming the object.
#[derive(Debug, Clone)]
pub struct FakeGpu {
    /// What it says it can do.
    pub caps: DeviceCaps,
    /// The format it says its surface has.
    pub surface_format: Option<TextureFormat>,
    /// The size it says its surface has.
    pub surface_size: (u32, u32),
    shared: Arc<Shared>,
}

impl Default for FakeGpu {
    fn default() -> Self {
        Self {
            caps: DeviceCaps::default(),
            surface_format: Some(TextureFormat::Bgra8UnormSrgb),
            surface_size: (3, 3),
            shared: Arc::default(),
        }
    }
}

impl FakeGpu {
    /// Creates a GPU that makes whatever it is asked to.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a GPU that numbers what it makes from `first`.
    pub fn counting_from(first: usize) -> Self {
        let gpu = Self::default();
        gpu.shared.made.store(first - 1, Ordering::SeqCst);
        gpu
    }

    /// Creates a GPU whose encoders finish into no command buffer.
    pub fn unfinishable() -> Self {
        let gpu = Self::default();
        gpu.shared.unfinishable.store(true, Ordering::SeqCst);
        gpu
    }

    /// Refuses, from now on, each ask `refuses` answers `true` to.
    ///
    /// It replaces what was refused before.
    pub fn refuse_when(&self, refuses: impl FnMut(Ask) -> bool + Send + 'static) {
        *self.shared.refuses.lock_recovered() = Some(Refuses(Box::new(refuses)));
    }

    /// Refuses the `nth` object of `kinds` it is asked to make from now on, counted from 1.
    pub fn refuse_the(&self, nth: usize, kinds: &[GpuKind]) {
        let kinds = kinds.to_vec();
        let mut asked = 0;
        self.refuse_when(move |ask| {
            asked += usize::from(ask.makes(&kinds));
            ask.makes(&kinds) && asked == nth
        });
    }

    /// Refuses nothing from now on.
    pub fn refuse_nothing(&self) {
        *self.shared.refuses.lock_recovered() = None;
    }

    /// Returns everything done so far, in order.
    pub fn events(&self) -> Vec<Event> {
        self.shared.events.lock_recovered().clone()
    }

    /// Forgets what was done so far; what was made is still held.
    pub fn forget(&self) {
        let mut events = self.shared.events.lock_recovered();
        let past = std::mem::take(&mut *events);
        self.shared.past.lock_recovered().extend(past);
    }

    /// Runs `work` and forgets what it did, leaving what was done before it.
    ///
    /// For work the GPU does for another than what a test watches.
    pub fn aside<T>(&self, work: impl FnOnce() -> T) -> T {
        let before = self.shared.events.lock_recovered().len();
        let done = work();
        let mut events = self.shared.events.lock_recovered();
        let aside = events.split_off(before);
        self.shared.past.lock_recovered().extend(aside);
        done
    }

    /// Runs `read` over what was done so far and keeps what it picks, in order.
    pub fn pick<T>(&self, read: impl FnMut(&Event) -> Option<T>) -> Vec<T> {
        let events = self.shared.events.lock_recovered();
        events.iter().filter_map(read).collect()
    }

    /// Runs `read` over everything ever done, what was forgotten first.
    pub fn pick_ever<T>(&self, mut read: impl FnMut(&Event) -> Option<T>) -> Vec<T> {
        let events = self.shared.events.lock_recovered();
        let past = self.shared.past.lock_recovered();
        let ever = past.iter().chain(events.iter());
        ever.filter_map(&mut read).collect()
    }

    /// Returns what was made.
    pub fn made(&self) -> Vec<Made> {
        self.pick(|event| match event {
            Event::Made(made) => Some(made.clone()),
            _ => None,
        })
    }

    /// Returns what was made of `kind`.
    pub fn made_of(&self, kind: GpuKind) -> Vec<Made> {
        let mut made = self.made();
        made.retain(|made| made.kind() == kind);
        made
    }

    /// Returns the object `id` of `kind`, if it was ever made.
    pub fn find(&self, kind: GpuKind, id: usize) -> Option<Made> {
        let found = self.pick_ever(|event| match event {
            Event::Made(made) if made.kind() == kind && made.id == id => Some(made.clone()),
            _ => None,
        });
        found.into_iter().next()
    }

    /// Returns how many objects of `kinds` it was asked to make, the refused ones too.
    pub fn asked(&self, kinds: &[GpuKind]) -> usize {
        let asked = self.pick(|event| match event {
            Event::Made(made) => Some(made.kind()),
            Event::Refused(kind) => Some(*kind),
            _ => None,
        });
        asked.iter().filter(|kind| kinds.contains(kind)).count()
    }

    /// Returns what it was asked to destroy, held or not.
    pub fn destroyed(&self) -> Vec<(GpuKind, usize)> {
        self.pick(|event| match event {
            Event::Destroyed(kind, id) => Some((*kind, *id)),
            _ => None,
        })
    }

    /// Returns the numbers of the objects of `kind` it was asked to destroy.
    pub fn destroyed_of(&self, kind: GpuKind) -> Vec<usize> {
        let destroyed = self.destroyed().into_iter();
        destroyed
            .filter(|(of, _)| *of == kind)
            .map(|(_, id)| id)
            .collect()
    }

    /// Returns whether the object `id` of `kind` was ever asked to be destroyed.
    pub fn is_destroyed(&self, kind: GpuKind, id: usize) -> bool {
        self.shared.is_destroyed(kind, id)
    }

    /// Returns what it ever made and was not asked to destroy.
    pub fn alive(&self) -> Vec<Made> {
        let mut alive = self.pick_ever(|event| match event {
            Event::Made(made) => Some(made.clone()),
            _ => None,
        });
        alive.retain(|made| !self.is_destroyed(made.kind(), made.id));
        alive
    }

    /// Returns what it holds of `kind`.
    pub fn alive_of(&self, kind: GpuKind) -> Vec<Made> {
        let mut alive = self.alive();
        alive.retain(|made| made.kind() == kind);
        alive
    }

    /// Returns what `bind_group` binds at `binding`.
    pub fn bound_at(&self, bind_group: BindGroupId, binding: u32) -> Option<BoundResource> {
        match self.find(GpuKind::BindGroup, bind_group.0)?.object {
            GpuObject::BindGroup { entries, .. } => {
                let bound = entries.into_iter().find(|(at, _)| *at == binding);
                bound.map(|(_, bound)| bound)
            }
            _ => None,
        }
    }

    /// Returns the buffer `bind_group` binds at 0.
    ///
    /// # Panics
    ///
    /// Panics when it binds none.
    pub fn buffer_of(&self, bind_group: BindGroupId) -> BufferId {
        match self.bound_at(bind_group, 0) {
            Some(BoundResource::Buffer(buffer)) => buffer,
            other => panic!("{bind_group:?} binds a buffer at 0, not {other:?}"),
        }
    }

    /// Returns the bytes written in the buffers, write by write.
    pub fn writes(&self) -> Vec<Write> {
        self.pick(|event| match event {
            Event::Wrote(write) => Some(write.clone()),
            _ => None,
        })
    }

    /// Returns the writes in `buffer`.
    pub fn writes_to(&self, buffer: BufferId) -> Vec<Write> {
        let mut writes = self.writes();
        writes.retain(|write| write.buffer == buffer);
        writes
    }

    /// Returns the bytes written last in `buffer` at `offset`.
    ///
    /// # Panics
    ///
    /// Panics when none were.
    pub fn last_write_at(&self, buffer: BufferId, offset: u64) -> Vec<u8> {
        let mut writes = self.writes_to(buffer).into_iter().rev();
        let last = writes.find(|write| write.offset == offset);
        last.unwrap_or_else(|| panic!("nothing was written to {buffer:?} at {offset}"))
            .data
    }

    /// Returns the bytes `buffer` holds: what was written in it, over zeros.
    ///
    /// # Panics
    ///
    /// Panics when it was not made here.
    pub fn contents(&self, buffer: BufferId) -> Vec<u8> {
        let made = self.find(GpuKind::Buffer, buffer.0);
        let size = made
            .unwrap_or_else(|| panic!("{buffer:?} was not made here"))
            .size();
        let writes = self.pick_ever(|event| match event {
            Event::Wrote(write) if write.buffer == buffer => Some(write.clone()),
            _ => None,
        });
        let mut bytes = vec![0; size as usize];
        for write in writes {
            let start = write.offset as usize;
            bytes[start..start + write.data.len()].copy_from_slice(&write.data);
        }
        bytes
    }

    /// Returns the texels written in the textures, write by write.
    pub fn uploads(&self) -> Vec<Upload> {
        self.pick(|event| match event {
            Event::Uploaded(upload) => Some(upload.clone()),
            _ => None,
        })
    }

    /// Returns the command buffer of each encoder opened.
    pub fn opened(&self) -> Vec<CommandBufferId> {
        self.pick(|event| match event {
            Event::Opened(buffer) => Some(*buffer),
            _ => None,
        })
    }

    /// Returns the command buffer of each encoder finished.
    pub fn finished(&self) -> Vec<CommandBufferId> {
        self.pick(|event| match event {
            Event::Finished(buffer) => Some(*buffer),
            _ => None,
        })
    }

    /// Returns the command buffers submitted.
    pub fn submitted(&self) -> Vec<CommandBufferId> {
        self.pick(|event| match event {
            Event::Submitted(buffer) => Some(*buffer),
            _ => None,
        })
    }

    /// Returns the render passes recorded.
    pub fn passes(&self) -> Vec<RecordedPass> {
        self.pick(|event| match event {
            Event::Drew(pass) => Some(pass.clone()),
            _ => None,
        })
    }

    /// Returns the render passes recorded in `buffer`.
    pub fn passes_into(&self, buffer: CommandBufferId) -> Vec<RecordedPass> {
        let mut passes = self.passes();
        passes.retain(|pass| pass.buffer == buffer);
        passes
    }

    /// Returns the draws recorded, whatever their pass, in the order they were made.
    pub fn draws(&self) -> Vec<Draw> {
        let passes = self.passes().into_iter();
        let mut draws: Vec<Draw> = passes.flat_map(|pass| pass.draws).collect();
        draws.sort_by_key(|draw| draw.seq);
        draws
    }

    /// Returns the workgroups of each compute dispatch recorded.
    pub fn dispatches(&self) -> Vec<(u32, u32, u32)> {
        self.pick(|event| match event {
            Event::Dispatched(_, workgroups) => Some(*workgroups),
            _ => None,
        })
    }

    /// Returns the copies between textures of the command buffers submitted, in the order
    /// they run.
    pub fn copies(&self) -> Vec<TextureCopy> {
        let recorded = self.pick_ever(|event| match event {
            Event::Copied(copy) => Some(*copy),
            _ => None,
        });
        let submitted = self.submitted().into_iter();
        submitted
            .flat_map(|buffer| recorded.iter().filter(move |copy| copy.buffer == buffer))
            .copied()
            .collect()
    }
}

/// What a fake GPU and its encoders write in.
#[derive(Debug, Default)]
struct Shared {
    /// How many objects were made.
    made: AtomicUsize,
    /// How many encoders were opened.
    opened: AtomicUsize,
    /// How many draws were recorded.
    draws: AtomicUsize,
    events: Mutex<Vec<Event>>,
    /// What a test told to forget, kept to know what is held.
    past: Mutex<Vec<Event>>,
    /// What it was ever asked to destroy.
    destroyed: Mutex<HashSet<(GpuKind, usize)>>,
    refuses: Mutex<Option<Refuses>>,
    /// Whether an encoder finishes into no command buffer.
    unfinishable: AtomicBool,
}

impl Shared {
    /// Writes `event` down.
    fn note(&self, event: Event) {
        if let Event::Destroyed(kind, id) = event {
            self.destroyed.lock_recovered().insert((kind, id));
        }
        self.events.lock_recovered().push(event);
    }

    /// Tells whether the object `id` of `kind` was ever asked to be destroyed.
    fn is_destroyed(&self, kind: GpuKind, id: usize) -> bool {
        self.destroyed.lock_recovered().contains(&(kind, id))
    }

    /// Checks that the object `id` of `kind` was not destroyed.
    fn usable(&self, kind: GpuKind, id: usize) -> Result<(), ResourceError> {
        let gone = self.is_destroyed(kind, id);
        (!gone).then_some(()).ok_or(ResourceError::NotFound)
    }

    /// Checks that a command may be recorded on the object `id` of `kind`.
    ///
    /// # Panics
    ///
    /// Panics when it was destroyed.
    fn recordable(&self, kind: GpuKind, id: usize) {
        let gone = self.is_destroyed(kind, id);
        assert!(!gone, "a command uses {kind:?} {id}, which was destroyed");
    }

    /// Checks that `ask` is not one a test told to refuse.
    fn check(&self, ask: Ask) -> Result<(), ResourceError> {
        let mut refuses = self.refuses.lock_recovered();
        if refuses.as_mut().is_some_and(|refuses| (refuses.0)(ask)) {
            return Err(ResourceError::BackendError(
                "refused by the fake GPU".into(),
            ));
        }
        Ok(())
    }
}

/// What a test told a GPU to refuse.
struct Refuses(Box<dyn FnMut(Ask) -> bool + Send>);

impl fmt::Debug for Refuses {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Refuses")
    }
}

#[cfg(test)]
mod tests;
