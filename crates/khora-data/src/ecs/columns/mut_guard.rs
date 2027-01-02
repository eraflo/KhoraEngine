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

//! `Mut`: writable access to one component's row, which notes the write.

use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};

use crate::ecs::{ColumnTicks, Tick};

/// Writable access to one row of one component, which notes its first write.
///
/// Reading through it (`Deref`) is not a change; the first write through it
/// (`DerefMut`) stamps the row with the run's tick. See the book:
/// concepts/change-detection.md, "Writing: the guard".
///
/// Not `Send`: guards over rows of one column note their writes in the same
/// ticks, so two of them on two threads would race on them.
pub struct Mut<'w, T> {
    value: *mut T,
    writes: ColumnWrites,
    row: u32,
    tick: Tick,
    stamped: bool,
    _row: PhantomData<&'w mut T>,
}

impl<'w, T> Mut<'w, T> {
    /// Returns a guard over `value`, row `row` of the column whose ticks are `ticks`.
    ///
    /// # Safety
    ///
    /// As [`noting`](Self::noting)'s.
    #[cfg(test)]
    pub(crate) unsafe fn new(
        value: *mut T,
        ticks: *mut ColumnTicks,
        row: usize,
        tick: Tick,
    ) -> Self {
        let writes = ColumnWrites {
            ticks,
            epoch: std::ptr::null_mut(),
            rows_to_watch: 0,
        };
        // SAFETY: the caller's contract.
        unsafe { Self::noting(value, writes, row, tick) }
    }

    /// Returns a guard over `value`, row `row` of the column whose writes are noted in `writes`.
    ///
    /// Its first write stamps `tick`. Guards over one column may live together.
    ///
    /// # Safety
    ///
    /// `value` and what `writes` points to are valid for `'w`; no other
    /// reference to `*value` is live while the guard is, nor to the ticks or
    /// the epoch when the guard is written through; `row` is `value`'s row.
    #[inline]
    pub(crate) unsafe fn noting(
        value: *mut T,
        writes: ColumnWrites,
        row: usize,
        tick: Tick,
    ) -> Self {
        Self {
            value,
            writes,
            row: row as u32,
            tick,
            stamped: false,
            _row: PhantomData,
        }
    }

    /// Writes `value` only when it differs from the one held; returns whether it wrote.
    pub fn set_if_neq(&mut self, value: T) -> bool
    where
        T: PartialEq,
    {
        if **self == value {
            return false;
        }
        **self = value;
        true
    }

    /// Returns the value writable without stamping the row: the write is not seen as a change.
    pub fn bypass_change_detection(&mut self) -> &mut T {
        // SAFETY: `value` is valid for `'w` and no other reference to it is
        // live (see `noting`); the borrow is tied to `&mut self`.
        unsafe { &mut *self.value }
    }

    /// Returns the value writable for all of `'w`, stamping the row now as though written.
    pub fn into_inner(mut self) -> &'w mut T {
        self.stamp();
        // SAFETY: as `bypass_change_detection`; the guard is consumed, so the
        // value is reached through this reference alone for `'w`.
        unsafe { &mut *self.value }
    }

    /// Notes the write, once.
    #[inline]
    fn stamp(&mut self) {
        if !self.stamped {
            self.stamped = true;
            // SAFETY: what `writes` points to is valid for `'w` and no
            // reference to it is live (see `noting`).
            unsafe { self.writes.note(self.row as usize, self.tick) }
        }
    }
}

impl<T> Deref for Mut<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        // SAFETY: `value` is valid for `'w` and no other reference to it is
        // live (see `noting`); the borrow is tied to `&self`.
        unsafe { &*self.value }
    }
}

impl<T> DerefMut for Mut<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        self.stamp();
        // SAFETY: as `bypass_change_detection`.
        unsafe { &mut *self.value }
    }
}

impl<T: fmt::Debug> fmt::Debug for Mut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}

/// Where the writes to one column of a page are noted.
#[derive(Clone, Copy)]
pub(crate) struct ColumnWrites {
    /// The column's ticks, null when it keeps none.
    pub(crate) ticks: *mut ColumnTicks,
    /// The change epoch of the column's domain, raised with a write; null when none is.
    pub(crate) epoch: *mut u64,
    /// How many rows gain a tick each on the first write, when they have none yet.
    ///
    /// The page's for an observed column, 0 for one nobody watches.
    pub(crate) rows_to_watch: u32,
}

impl ColumnWrites {
    /// Notes a write of row `row` at `tick`.
    ///
    /// # Safety
    ///
    /// The ticks and the epoch are valid, and no reference to either is live.
    #[inline]
    unsafe fn note(&self, row: usize, tick: Tick) {
        // SAFETY: the caller's contract; the references made here end before this returns.
        unsafe {
            if let Some(ticks) = self.ticks.as_mut() {
                if self.rows_to_watch != 0 {
                    ticks.materialize(self.rows_to_watch as usize);
                }
                ticks.stamp(row, tick);
            }
            if let Some(epoch) = self.epoch.as_mut() {
                *epoch = (*epoch).max(tick.0);
            }
        }
    }
}
