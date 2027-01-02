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

//! `Changed<T>`: the filter that keeps the entities whose `T` was written
//! after the query's `since`.

use khora_core::ecs::entity::EntityId;

use super::{FetchContext, HeldRows, Seat, WorldQuery};
use crate::ecs::entity::EntityMetadata;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{Component, ComponentKey, Tick, World};
use std::{any::TypeId, marker::PhantomData};

/// A `WorldQuery` filter that matches the entities holding a `T` written
/// after the query's [`since`](super::Query::since) tick.
///
/// It requires `T`, as `&T` does, and yields `()`. A row it cannot rule out is
/// kept. See the book: concepts/change-detection.md, "Reading: `Changed<T>`".
pub struct Changed<T: Component>(PhantomData<T>);

impl<T: Component> WorldQuery for Changed<T> {
    type Item<'a> = ();
    type Filter = ChangedRows;
    type Columns = ();
    type Join = Seat<(bool, ChangedRows)>;

    fn type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    /// Returns nothing: the filter reads `T`'s ticks, never its value, so it
    /// may stand beside a `&mut T` term.
    fn accessed_type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    fn page_passes(page: &ComponentPage, since: Tick) -> bool {
        page.ticks
            .get(&ComponentKey::of::<T>())
            .is_none_or(|ticks| ticks.summary > since)
    }

    fn filter(page: &ComponentPage, since: Tick) -> ChangedRows {
        ChangedRows::of::<T>(page, since)
    }

    #[inline]
    unsafe fn row_passes(changed: &ChangedRows, row: usize) -> bool {
        // SAFETY: the caller's contract.
        unsafe { (size_of::<T>() != 0 || changed.held.holds(row)) && changed.keeps(row) }
    }

    // The rows that reach a fetch passed `row_passes` on their page.
    unsafe fn columns(_page: *mut ComponentPage, _ctx: &FetchContext<'_>) {}

    #[inline]
    unsafe fn fetch<'a>(_columns: &(), _row: usize, _tick: Tick) -> Self::Item<'a> {}

    fn joining(world: &World) -> Self::Join {
        Seat::of::<T>(world)
    }

    #[inline]
    unsafe fn admits(
        seat: &mut Self::Join,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> bool {
        // SAFETY: the caller's contract.
        unsafe {
            let find = |page: *mut ComponentPage| {
                let whole = (*page).columns.contains_key(&ComponentKey::of::<T>());
                (whole, ChangedRows::of::<T>(&*page, ctx.since))
            };
            seat.on_page_of(metadata, ctx, find)
                .is_some_and(|((whole, changed), row)| {
                    (*whole || changed.held.holds(row)) && changed.keeps(row)
                })
        }
    }

    #[inline]
    unsafe fn join<'a>(
        _seat: &mut Self::Join,
        _entity: EntityId,
        _metadata: &EntityMetadata,
        _ctx: &FetchContext<'_>,
    ) -> Option<Self::Item<'a>> {
        Some(())
    }
}

/// Which rows of one page hold a `T` written after a tick, as known when the page is come to.
///
/// A write made since through the query itself is of a row it already judged.
#[derive(Clone, Copy)]
pub struct ChangedRows {
    /// The rows that hold `T`, if it is a marker.
    held: HeldRows,
    /// Every row's answer, when they have no tick each to tell them apart.
    all: Option<bool>,
    /// Each row's own tick.
    ticks: *const u64,
    len: usize,
    since: u64,
}

impl ChangedRows {
    /// Returns the rows of `page` whose `T` may have been written after `since`, as
    /// [`ColumnTicks::changed_since`](crate::ecs::ColumnTicks::changed_since) says of one.
    fn of<T: Component>(page: &ComponentPage, since: Tick) -> Self {
        let ticks = page.column_ticks(ComponentKey::of::<T>());
        let (all, rows) = match ticks {
            None => (Some(true), None),
            Some(ticks) if ticks.summary <= since => (Some(false), None),
            Some(ticks) => match &ticks.rows {
                Some(rows) if since >= ticks.floor => (None, Some(rows)),
                _ => (Some(true), None),
            },
        };
        Self {
            held: HeldRows::of::<T>(page),
            all,
            // The buffer's own pointer, never one to a slice over it: a guard of the same
            // query notes its write there between two rows.
            ticks: rows.map_or(std::ptr::null(), Vec::as_ptr),
            len: rows.map_or(0, Vec::len),
            since: since.0,
        }
    }

    /// Returns whether row `row` may have been written after the tick.
    ///
    /// # Safety
    ///
    /// The page these rows are of is valid, and none of them moved since.
    #[inline]
    unsafe fn keeps(&self, row: usize) -> bool {
        match self.all {
            Some(all) => all,
            // SAFETY: `row` is in bounds, checked first; the caller's contract for the rest.
            None => row >= self.len || unsafe { *self.ticks.add(row) } > self.since,
        }
    }
}
