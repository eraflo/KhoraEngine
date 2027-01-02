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

//! `QueryMut`: iterating a query over an exclusive `&mut World`.

use super::cursor::Cursor;
use super::{QueryWalk, WorldQuery, Writable};
use crate::ecs::{ComponentKey, Tick, World};
use std::marker::PhantomData;

/// An iterator that yields the results of a mutable `WorldQuery`.
///
/// This struct is created by the [`World::query_mut()`] method.
pub struct QueryMut<'a, Q: WorldQuery> {
    cursor: Cursor<Q>,
    /// Holds the `&'a mut World` borrow for the iterator's lifetime.
    _world: PhantomData<(&'a mut World, Q)>,
}

impl<'a, Q: WorldQuery> QueryMut<'a, Q> {
    /// Creates the iterator `World::query_mut` returns.
    pub(crate) fn new(world: &'a mut World, walk: QueryWalk) -> Self {
        let pages = world.storage.pages.as_mut_ptr();
        let world: *mut World = world;
        // SAFETY: the world is exclusively borrowed for `'a`, which the iterator holds.
        let cursor = unsafe {
            let keys = Q::mutable_type_ids().into_iter().map(ComponentKey::Rust);
            let writable = keys.filter_map(|key| {
                let domain = (*world).storage.registry.domain_of(key)?;
                Some(Writable::of(world, key, domain))
            });
            let writable = writable.collect();
            Cursor::new(world, pages, walk, writable)
        };
        Self {
            cursor,
            _world: PhantomData,
        }
    }
}

impl<'a, Q: WorldQuery> QueryMut<'a, Q> {
    /// Sets the tick the query's [`Changed`](super::Changed) terms compare against.
    ///
    /// They keep the rows written after it; under the default `Tick(0)`, every row counts.
    pub fn since(mut self, since: Tick) -> Self {
        self.cursor.since(since);
        self
    }
}

impl<'a, Q: WorldQuery> Iterator for QueryMut<'a, Q> {
    type Item = Q::Item<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        // SAFETY: the world is exclusively borrowed for `'a` (see `new`).
        unsafe { self.cursor.next() }
    }
}
