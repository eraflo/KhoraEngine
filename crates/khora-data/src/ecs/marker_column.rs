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

//! One marker of a page: which rows hold it.

use crate::ecs::{AnyVec, DomainBitset, PageColumn};

/// A marker, a component with nothing in it, over the rows of one page: a bit per row.
///
/// It keeps one value per row that holds it, as a column of a zero-sized type,
/// which takes no memory: the marker's `Clone` and `Drop` run as any
/// component's do. All its values are alike, so the first stands for any row's.
/// See the book: concepts/ecs.md, "Markers".
pub(crate) struct MarkerColumn {
    /// Bit `i` set when row `i` holds the marker.
    rows: DomainBitset,
    /// How many rows hold it.
    count: usize,
    /// One value per row that holds it, in no order.
    pub(crate) values: PageColumn,
}

impl MarkerColumn {
    /// Returns the marker held by no row, its values to go in the empty column `values`.
    pub(crate) fn new(values: Box<dyn AnyVec>) -> Self {
        Self {
            rows: DomainBitset::new(),
            count: 0,
            values: PageColumn::new(values),
        }
    }

    /// Returns the marker as it is now, sharing its values with this one until either writes.
    pub(crate) fn photo(&mut self) -> Self {
        Self {
            rows: self.rows.clone(),
            count: self.count,
            values: self.values.share(),
        }
    }

    /// Returns how many rows hold the marker.
    #[inline]
    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// Returns whether row `row` holds the marker.
    #[inline]
    pub(crate) fn holds(&self, row: usize) -> bool {
        self.rows.is_set(row as u32)
    }

    /// Gives the marker to row `row`, `push` pushing its value.
    ///
    /// Returns `false`, giving nothing, when `push` did not write exactly one value.
    pub(crate) fn give(&mut self, row: usize, push: impl FnOnce(&mut dyn AnyVec)) -> bool {
        let given = Given(self);
        push(&mut *given.0.values);
        let whole = given.0.values.len() == given.0.count + 1;
        if whole {
            given.0.keep(row);
        }
        whole
    }

    /// Marks row `row` as holding the value pushed last.
    pub(crate) fn keep(&mut self, row: usize) {
        self.rows.set(row as u32);
        self.count += 1;
    }

    /// Takes the marker off row `row`, dropping its value.
    pub(crate) fn take(&mut self, row: usize) {
        self.values.make_own();
        self.forget(row);
        self.drop_spare_values();
    }

    /// Takes over the rows of `other`, the same marker over a page whose rows now start at `base`.
    pub(crate) fn append(&mut self, mut other: Self, base: usize) {
        self.values.append_from(&mut *other.values);
        for row in other.rows.indices() {
            self.rows.set(row + base as u32);
        }
        self.count += other.count;
    }

    /// Follows the removal of row `row` of the page, whose last row `last` takes its place.
    ///
    /// The value of a removed row is left spare: see
    /// [`drop_spare_values`](Self::drop_spare_values).
    pub(crate) fn follow_swap_remove(&mut self, row: usize, last: usize) {
        self.forget(row);
        if row != last && self.holds(last) {
            self.rows.clear(last as u32);
            self.rows.set(row as u32);
        }
    }

    /// Drops the values no row holds: those of a row removed, or never finished.
    pub(crate) fn drop_spare_values(&mut self) {
        self.values.cut(self.count);
    }

    fn forget(&mut self, row: usize) {
        if self.holds(row) {
            self.rows.clear(row as u32);
            self.count -= 1;
        }
    }
}

/// A marker being given a value, taken back unless a row keeps it.
struct Given<'a>(&'a mut MarkerColumn);

impl Drop for Given<'_> {
    fn drop(&mut self) {
        self.0.drop_spare_values();
    }
}
