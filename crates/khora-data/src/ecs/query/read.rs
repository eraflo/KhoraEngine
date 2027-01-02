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

//! `Query`: iterating a query over a shared `&World`.

use super::cursor::Cursor;
use super::{QueryWalk, ReadOnlyWorldQuery, WorldQuery};
use crate::ecs::{Tick, World};
use std::marker::PhantomData;

/// An iterator that yields the results of a `WorldQuery`.
///
/// This struct is created by the [`World::query()`] method.
pub struct Query<'a, Q: WorldQuery> {
    cursor: Cursor<Q>,
    /// Holds the `&'a World` borrow for the iterator's lifetime.
    _world: PhantomData<(&'a World, Q)>,
}

impl<'a, Q: ReadOnlyWorldQuery> Query<'a, Q> {
    /// Creates the iterator `World::query` returns.
    pub(crate) fn new(world: &'a World, walk: QueryWalk) -> Self {
        let pages = world.storage.pages.as_ptr().cast_mut();
        Self {
            // SAFETY: the world is borrowed for `'a`, which the iterator holds, and a
            // `ReadOnlyWorldQuery` never writes through the pages' pointer.
            cursor: unsafe { Cursor::new(world, pages, walk, Vec::new()) },
            _world: PhantomData,
        }
    }
}

impl<'a, Q: WorldQuery> Query<'a, Q> {
    /// Sets the tick the query's [`Changed`](super::Changed) terms compare against.
    ///
    /// They keep the rows written after it. Under the default `Tick(0)`, every
    /// row counts: an observer that has seen nothing sees everything.
    pub fn since(mut self, since: Tick) -> Self {
        self.cursor.since(since);
        self
    }
}

impl<'a, Q: WorldQuery> Iterator for Query<'a, Q> {
    type Item = Q::Item<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        // SAFETY: the world is borrowed for `'a` (see `new`).
        unsafe { self.cursor.next() }
    }
}
