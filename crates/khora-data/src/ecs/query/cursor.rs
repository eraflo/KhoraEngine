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

//! The `Cursor`: a query on its way through the pages, for a shared world and a writable one.

use super::{FetchContext, QueryMode, QueryWalk, WorldQuery, Writable};
use crate::ecs::entity::EntityMetadata;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{Tick, World};
use khora_core::ecs::entity::EntityId;

/// A query on its way through the pages its walk names.
///
/// What a term needs of a page is found when the page is come to, not at each row.
pub(super) struct Cursor<Q: WorldQuery> {
    world: *const World,
    /// The world's pages, reached through their buffer's pointer alone: a reference to one
    /// would end the pointers the guards handed out hold.
    pages: *mut ComponentPage,
    page_count: usize,
    walk: QueryWalk,
    /// What the terms find their component of each entity with, when the walk joins.
    join: Option<Q::Join>,
    /// The page whose rows are read, among the walk's: one past it.
    next_page: usize,
    /// The next row of that page; in an entity scan, the next slot of the entity store.
    row: usize,
    rows: usize,
    /// The rows of the page, `None` before the first.
    here: Option<Here<Q>>,
    /// The tick a write carries.
    tick: Tick,
    /// The tick the `Changed` terms compare against.
    since: Tick,
    /// The writable terms (see [`FetchContext`]).
    writable: Vec<Writable>,
}

impl<Q: WorldQuery> Cursor<Q> {
    /// Creates the cursor of `walk` over `world`, whose page buffer is `pages`.
    ///
    /// # Safety
    ///
    /// `world` is borrowed for as long as the cursor and its items live, exclusively if `Q`
    /// writes; then `pages` and `writable` came from that exclusive borrow.
    pub(super) unsafe fn new(
        world: *const World,
        pages: *mut ComponentPage,
        walk: QueryWalk,
        writable: Vec<Writable>,
    ) -> Self {
        // SAFETY: the caller's contract; the reference ends before this returns.
        let shared = unsafe { &*world };
        Self {
            world,
            pages,
            page_count: shared.storage.pages.len(),
            join: walk.joins.then(|| Q::joining(shared)),
            walk,
            next_page: 0,
            row: 0,
            rows: 0,
            here: None,
            tick: shared.current_tick(),
            since: Tick::default(),
            writable,
        }
    }

    /// Sets the tick the `Changed` terms compare against.
    pub(super) fn since(&mut self, since: Tick) {
        self.since = since;
    }

    /// Returns the next item.
    ///
    /// # Safety
    ///
    /// The world is borrowed for `'a`, as [`new`](Self::new) asks.
    #[inline]
    pub(super) unsafe fn next<'a>(&mut self) -> Option<Q::Item<'a>> {
        // SAFETY: the caller's contract.
        unsafe {
            match (self.walk.mode, &self.join) {
                (QueryMode::EntityScan, _) => self.next_of_all(),
                (_, Some(_)) => self.next_joined(),
                _ => self.next_on_page(),
            }
        }
    }

    /// Returns the next item of a query that reads the rows of its pages alone.
    #[inline]
    unsafe fn next_on_page<'a>(&mut self) -> Option<Q::Item<'a>> {
        loop {
            while self.row < self.rows {
                let row = self.row;
                self.row += 1;
                let here = self.here.as_mut()?;
                // SAFETY: the world is borrowed (see `new`); `row` is a row of the page, which
                // the walk names because it matches `Q`; no row moves while the query runs, and
                // each is come to once.
                unsafe {
                    if here.has_orphans && !here.is_live(&*self.world, row) {
                        continue;
                    }
                    if !Q::row_passes(&here.filter, row) {
                        continue;
                    }
                    let columns = match &here.columns {
                        Some(columns) => columns,
                        None => {
                            let ctx = FetchContext {
                                world: self.world,
                                pages: self.pages,
                                page_count: self.page_count,
                                tick: self.tick,
                                since: self.since,
                                writable: &self.writable,
                            };
                            here.columns.insert(Q::columns(here.page, &ctx))
                        }
                    };
                    return Some(Q::fetch(columns, row, self.tick));
                }
            }
            // SAFETY: as above.
            unsafe { self.come_to_next_page()? }
        }
    }

    /// Returns the next item of a query that finds some component of each entity elsewhere than
    /// on the page it walks.
    unsafe fn next_joined<'a>(&mut self) -> Option<Q::Item<'a>> {
        loop {
            while self.row < self.rows {
                let row = self.row;
                self.row += 1;
                let here = self.here.as_ref()?;
                // SAFETY: the world is borrowed (see `new`); `row` is a row of the page; an
                // entity has one live row there, so each is joined once.
                unsafe {
                    let entity = *here.entities.add(row);
                    let bitset = &self.walk.combined_bitset;
                    if bitset.as_ref().is_some_and(|all| !all.is_set(entity.index)) {
                        continue;
                    }
                    // One domain drives and holds every required term: its page judges them.
                    if self.walk.mode == QueryMode::Native && !Q::row_passes(&here.filter, row) {
                        continue;
                    }
                    let world = &*self.world;
                    if here.has_orphans && !here.is_live(world, row) {
                        continue;
                    }
                    let Some((_, Some(metadata))) = world.entities.get(entity.index as usize)
                    else {
                        continue;
                    };
                    if let Some(item) = self.join(entity, metadata) {
                        return Some(item);
                    }
                }
            }
            // SAFETY: as above.
            unsafe { self.come_to_next_page()? }
        }
    }

    /// Returns the next item of a query naming no component: each live entity is joined once.
    unsafe fn next_of_all<'a>(&mut self) -> Option<Q::Item<'a>> {
        loop {
            // SAFETY: the world is borrowed (see `new`).
            let world = unsafe { &*self.world };
            let (entity, metadata) = world.entities.get(self.row)?;
            self.row += 1;
            // A vacated slot is a dead entity; an occupied one's id carries the live generation.
            let Some(metadata) = metadata else {
                continue;
            };
            // SAFETY: the metadata is the live entity's, and its slot is come to once.
            if let Some(item) = unsafe { self.join(*entity, metadata) } {
                return Some(item);
            }
        }
    }

    /// Returns the item of the live `entity`, each term found through `metadata`.
    ///
    /// # Safety
    ///
    /// As [`WorldQuery::join`]'s.
    #[inline]
    unsafe fn join<'a>(
        &mut self,
        entity: EntityId,
        metadata: &EntityMetadata,
    ) -> Option<Q::Item<'a>> {
        let ctx = FetchContext {
            world: self.world,
            pages: self.pages,
            page_count: self.page_count,
            tick: self.tick,
            since: self.since,
            writable: &self.writable,
        };
        // SAFETY: the caller's contract.
        unsafe {
            let join = self.join.as_mut()?;
            if !Q::admits(join, metadata, &ctx) {
                return None;
            }
            Q::join(join, entity, metadata, &ctx)
        }
    }

    /// Goes to the next page of the walk a row may pass on, `None` past the last.
    ///
    /// # Safety
    ///
    /// The world is borrowed, as [`new`](Self::new) asks.
    #[cold]
    unsafe fn come_to_next_page(&mut self) -> Option<()> {
        loop {
            let page_id = *self.walk.pages.get(self.next_page)?;
            self.next_page += 1;
            debug_assert!((page_id as usize) < self.page_count);
            // SAFETY: the walk names pages of the world; the reference ends before a term
            // reaches the page to write.
            let (page, read) = unsafe {
                let page = self.pages.add(page_id as usize);
                (page, &*page)
            };
            // Over several domains the other terms have no column here: only a join judges them.
            if self.walk.mode == QueryMode::Native && !Q::page_passes(read, self.since) {
                continue;
            }
            self.row = 0;
            self.rows = read.row_count();
            self.here = Some(Here {
                page,
                page_id,
                entities: read.entities.as_ptr(),
                has_orphans: read.has_orphans,
                filter: Q::filter(read, self.since),
                columns: None,
            });
            debug_assert!(
                // SAFETY: as above.
                read.has_orphans || (0..self.rows).all(|row| unsafe { self.is_live_here(row) }),
                "page {page_id} holds a dead row, and is not marked for compaction"
            );
            return Some(());
        }
    }

    /// Returns whether row `row` of the page is its entity's own.
    unsafe fn is_live_here(&self, row: usize) -> bool {
        // SAFETY: the world is borrowed (see `new`).
        let world = unsafe { &*self.world };
        // SAFETY: the caller names a row of the page.
        self.here
            .as_ref()
            .is_some_and(|here| unsafe { here.is_live(world, row) })
    }
}

/// The page a cursor is on.
struct Here<Q: WorldQuery> {
    page: *mut ComponentPage,
    page_id: u32,
    entities: *const EntityId,
    /// Whether a row may be dead: a migration left one here since the last compaction.
    has_orphans: bool,
    filter: Q::Filter,
    /// Where the items are, found at the first row that passes: a page none passes on is not
    /// written.
    columns: Option<Q::Columns>,
}

impl<Q: WorldQuery> Here<Q> {
    /// Returns whether row `row` is its entity's own, not one a migration left behind.
    ///
    /// # Safety
    ///
    /// `row` is a row of the page, which is one of `world`.
    unsafe fn is_live(&self, world: &World, row: usize) -> bool {
        // SAFETY: the caller's contract.
        let entity = unsafe { *self.entities.add(row) };
        world.is_live_row(entity, self.page_id, row)
    }
}
