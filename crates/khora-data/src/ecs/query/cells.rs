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

//! `Cells`: where the rows of one page are read and written, found once for the whole page.

use crate::ecs::columns::tick_cell::TickCell;
use crate::ecs::columns::ColumnWrites;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{Component, ComponentKey, Mut, Tick};

use super::FetchContext;

/// Where the `T` of one page are: a column of data, or the rows that hold a marker.
///
/// It stays true while no row of the page moves: a query borrows the world, so none does.
pub struct Cells<T> {
    /// The column's buffer, null when the page has none, or has it under another layout.
    values: *mut T,
    /// How many values the buffer holds: a component's own hooks wrote it, so it is checked.
    len: usize,
    /// The rows that hold `T`, if it is a marker.
    held: HeldRows,
}

impl<T: Component> Cells<T> {
    /// Returns where the `T` of `page` are read.
    #[inline]
    pub(crate) fn read(page: &ComponentPage) -> Self {
        let held = HeldRows::of::<T>(page);
        let column = page.columns.get(&ComponentKey::of::<T>());
        // The buffer's own pointer, never one to a slice over it.
        match column.and_then(|column| column.as_any().downcast_ref::<Vec<T>>()) {
            Some(values) => Self {
                values: values.as_ptr().cast_mut(),
                len: values.len(),
                held,
            },
            None => Self::absent(held),
        }
    }

    /// Returns where the `T` of `page` are written, a column shared with a photo copied first.
    ///
    /// # Safety
    ///
    /// `page` is valid and writable, and no reference to its columns is live.
    #[inline]
    unsafe fn written(page: *mut ComponentPage) -> Self {
        // SAFETY: the caller's contract; the references end before this returns.
        unsafe {
            let held = HeldRows::of::<T>(&*page);
            let column = (*page).columns.get_mut(&ComponentKey::of::<T>());
            match column.and_then(|column| column.as_any_mut().downcast_mut::<Vec<T>>()) {
                Some(values) => Self {
                    values: values.as_mut_ptr(),
                    len: values.len(),
                    held,
                },
                None => Self::absent(held),
            }
        }
    }

    fn absent(held: HeldRows) -> Self {
        Self {
            values: std::ptr::null_mut(),
            len: 0,
            held,
        }
    }

    /// Returns the pointer to row `row`'s `T`, `None` if it has none.
    ///
    /// # Safety
    ///
    /// The page these cells are of is valid, and no row of it moved since.
    #[inline]
    pub(crate) unsafe fn at(&self, row: usize) -> Option<*mut T> {
        if size_of::<T>() == 0 {
            // Nothing to point at: any aligned address is a marker's.
            let value = std::ptr::NonNull::dangling().as_ptr();
            // SAFETY: the caller's contract.
            return unsafe { self.held.holds(row) }.then_some(value);
        }
        // SAFETY: `row` is in bounds of the buffer, checked here.
        (row < self.len).then(|| unsafe { self.values.add(row) })
    }
}

impl<T> Clone for Cells<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Cells<T> {}

/// Where the `T` of one page are written, and where a write is noted.
pub struct WritableCells<T> {
    cells: Cells<T>,
    writes: ColumnWrites,
}

impl<T: Component> WritableCells<T> {
    /// Returns where the `T` of `page` are written, as `ctx` notes it.
    ///
    /// # Safety
    ///
    /// `page` is valid and writable, and no reference to its columns is live.
    #[inline]
    pub(crate) unsafe fn of(page: *mut ComponentPage, ctx: &FetchContext<'_>) -> Self {
        let key = ComponentKey::of::<T>();
        let (observed, epoch) = ctx.writable(key);
        // SAFETY: the caller's contract; the references made here end before this returns.
        unsafe {
            let rows = (*page).row_count() as u32;
            Self {
                cells: Cells::written(page),
                writes: ColumnWrites {
                    ticks: (*page)
                        .ticks
                        .get(&key)
                        .map_or(std::ptr::null_mut(), TickCell::as_ptr),
                    epoch,
                    rows_to_watch: if observed { rows } else { 0 },
                },
            }
        }
    }

    /// Returns the guard over row `row`'s `T`, `None` if it has none.
    ///
    /// # Safety
    ///
    /// The page stays valid and writable for `'w`, no row of it moved since these cells were
    /// found, and no other reference to that value is live.
    #[inline]
    pub(crate) unsafe fn guard<'w>(&self, row: usize, tick: Tick) -> Option<Mut<'w, T>> {
        // SAFETY: the caller's contract.
        unsafe {
            let value = self.cells.at(row)?;
            Some(Mut::noting(value, self.writes, row, tick))
        }
    }
}

impl<T> Clone for WritableCells<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for WritableCells<T> {}

/// The rows of one page that hold a marker, a bit each.
#[derive(Clone, Copy)]
pub struct HeldRows {
    words: *const u64,
    len: usize,
}

impl HeldRows {
    /// Returns the rows of `page` that hold the marker `T`; none for a component with data,
    /// which every row of its page holds.
    #[inline]
    pub(crate) fn of<T: Component>(page: &ComponentPage) -> Self {
        let marker = (size_of::<T>() == 0)
            .then(|| page.markers.get(&ComponentKey::of::<T>()))
            .flatten();
        let words: &[u64] = marker.map_or(&[], |marker| marker.words());
        Self {
            words: words.as_ptr(),
            len: words.len(),
        }
    }

    /// Returns whether row `row` holds the marker.
    ///
    /// # Safety
    ///
    /// The page these rows are of is valid, and none of them moved since.
    #[inline]
    pub(crate) unsafe fn holds(&self, row: usize) -> bool {
        let word = row / 64;
        // SAFETY: `word` is in bounds, checked first; the caller's contract for the rest.
        word < self.len && unsafe { *self.words.add(word) } & (1 << (row % 64)) != 0
    }
}
