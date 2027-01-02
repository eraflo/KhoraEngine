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

//! The `AnyVec` trait: a type-erased component column.

use std::any::Any;
use std::sync::Arc;

/// A component column whose concrete type its caller does not know.
///
/// Only the engine's own column types implement it: a query holds references
/// into a column while it reaches further rows, so a column must never move its
/// values by itself.
pub trait AnyVec: Any + Send + Sync + sealed::EngineColumn {
    /// Casts the trait object to `&dyn Any`.
    fn as_any(&self) -> &dyn Any;

    /// Casts the trait object to `&mut dyn Any`.
    fn as_any_mut(&mut self) -> &mut dyn Any;

    /// Performs a `swap_remove` on the underlying column, removing the element at `index`.
    fn swap_remove_any(&mut self, index: usize);

    /// Drops every row past the first `len`; a column no longer than that is left as it is.
    fn truncate(&mut self, len: usize);

    /// Moves every row of `rows`, a column of the same type, to the end of this one.
    ///
    /// # Panics
    ///
    /// If `rows` is a column of another type.
    fn append_from(&mut self, rows: &mut dyn AnyVec);

    /// Moves the rows into a column to share, leaving this one empty.
    fn move_into_arc(&mut self) -> Arc<dyn AnyVec>;

    /// Moves the rows into a column of their own, leaving this one empty.
    fn move_into_box(&mut self) -> Box<dyn AnyVec>;

    /// Returns a copy of the column.
    fn copied(&self) -> Box<dyn AnyVec>;

    /// Returns the number of rows the column holds.
    fn len(&self) -> usize;

    /// Returns whether the column holds no row.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Returns `rows` as the column type `C`, the one it is appended to.
///
/// # Panics
///
/// If it is of another type.
pub(in crate::ecs) fn of_the_same_type<C: 'static>(rows: &mut dyn AnyVec) -> &mut C {
    rows.as_any_mut()
        .downcast_mut()
        .expect("two columns of one component are of one type")
}

/// Keeps [`AnyVec`] to the column types of this crate.
pub(in crate::ecs) mod sealed {
    /// A column type of the engine.
    pub trait EngineColumn {}
}

impl<T: 'static + Send + Sync> sealed::EngineColumn for Vec<T> {}

impl<T: Clone + 'static + Send + Sync> AnyVec for Vec<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn append_from(&mut self, rows: &mut dyn AnyVec) {
        self.append(of_the_same_type::<Self>(rows));
    }

    fn move_into_arc(&mut self) -> Arc<dyn AnyVec> {
        Arc::new(std::mem::take(self))
    }

    fn move_into_box(&mut self) -> Box<dyn AnyVec> {
        Box::new(std::mem::take(self))
    }

    fn copied(&self) -> Box<dyn AnyVec> {
        Box::new(self.clone())
    }

    fn swap_remove_any(&mut self, index: usize) {
        self.swap_remove(index);
    }

    fn truncate(&mut self, len: usize) {
        Vec::truncate(self, len);
    }

    fn len(&self) -> usize {
        Vec::len(self)
    }
}
