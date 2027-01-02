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

//! `TickCell`: a column's ticks, which several write guards may note their writes in.

use std::cell::UnsafeCell;
use std::ops::{Deref, DerefMut};

use super::column_ticks::ColumnTicks;

/// A column's ticks, which the guards over its rows reach through one pointer each.
///
/// Guards over two rows of a column live together and note their writes in the same ticks:
/// a pointer taken from a plain `&mut` would end with the next one taken.
#[derive(Default)]
pub(crate) struct TickCell(UnsafeCell<ColumnTicks>);

// SAFETY: the ticks are written through `&mut self`, or through `as_ptr` by a guard, which
// holds the exclusive borrow of the world they are in and is not `Send`.
unsafe impl Sync for TickCell {}

impl TickCell {
    /// Returns the pointer a guard notes its writes through.
    ///
    /// Several may be held at once. Written through only under an exclusive borrow of the
    /// world, while no reference to the ticks is live.
    #[inline]
    pub(crate) fn as_ptr(&self) -> *mut ColumnTicks {
        self.0.get()
    }
}

impl Clone for TickCell {
    fn clone(&self) -> Self {
        Self(UnsafeCell::new((**self).clone()))
    }
}

impl Deref for TickCell {
    type Target = ColumnTicks;

    #[inline]
    fn deref(&self) -> &ColumnTicks {
        // SAFETY: nothing writes the ticks while a shared reference to the world lives, and a
        // guard's write ends before the next reference is made (see `as_ptr`).
        unsafe { &*self.0.get() }
    }
}

impl DerefMut for TickCell {
    #[inline]
    fn deref_mut(&mut self) -> &mut ColumnTicks {
        self.0.get_mut()
    }
}
