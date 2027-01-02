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

//! The terms that yield a component: `&T`, `&mut T` and their `Option` forms.

use khora_core::ecs::entity::EntityId;

use super::{Cells, FetchContext, HeldRows, Seat, WorldQuery, WritableCells};
use crate::ecs::entity::EntityMetadata;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{Component, Mut, Tick, World};
use std::any::TypeId;

/// What a term panics with when a component's hooks left its column short.
const NO_VALUE: &str = "a column holds one value per entity of its page";

impl<T: Component> WorldQuery for &T {
    type Item<'a> = &'a T;
    type Filter = HeldRows;
    type Columns = Cells<T>;
    type Join = Seat<Cells<T>>;

    fn type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn filter(page: &ComponentPage, _since: Tick) -> HeldRows {
        HeldRows::of::<T>(page)
    }

    #[inline]
    unsafe fn row_passes(held: &HeldRows, row: usize) -> bool {
        // SAFETY: the caller's contract.
        size_of::<T>() != 0 || unsafe { held.holds(row) }
    }

    unsafe fn columns(page: *mut ComponentPage, _ctx: &FetchContext<'_>) -> Cells<T> {
        // SAFETY: the caller's contract.
        Cells::read(unsafe { &*page })
    }

    #[inline]
    unsafe fn fetch<'a>(cells: &Cells<T>, row: usize, _tick: Tick) -> &'a T {
        // SAFETY: the caller's contract; the value is borrowed as the world is.
        unsafe { &*cells.at(row).expect(NO_VALUE) }
    }

    fn joining(world: &World) -> Self::Join {
        Seat::of::<T>(world)
    }

    #[inline]
    unsafe fn join<'a>(
        seat: &mut Self::Join,
        _entity: EntityId,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> Option<&'a T> {
        // SAFETY: the caller's contract; the value is borrowed as the world is.
        unsafe {
            let (cells, row) = seat.on_page_of(metadata, ctx, |page| Cells::read(&*page))?;
            cells.at(row).map(|value| &*value)
        }
    }
}

impl<T: Component> WorldQuery for &mut T {
    type Item<'a> = Mut<'a, T>;
    type Filter = HeldRows;
    type Columns = WritableCells<T>;
    type Join = Seat<WritableCells<T>>;

    fn type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn mutable_type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn filter(page: &ComponentPage, since: Tick) -> HeldRows {
        <&T>::filter(page, since)
    }

    #[inline]
    unsafe fn row_passes(held: &HeldRows, row: usize) -> bool {
        // SAFETY: the caller's contract.
        unsafe { <&T>::row_passes(held, row) }
    }

    unsafe fn columns(page: *mut ComponentPage, ctx: &FetchContext<'_>) -> WritableCells<T> {
        // SAFETY: the caller's contract.
        unsafe { WritableCells::of(page, ctx) }
    }

    #[inline]
    unsafe fn fetch<'a>(cells: &WritableCells<T>, row: usize, tick: Tick) -> Mut<'a, T> {
        // SAFETY: the caller's contract: each row once, so no other reference to the value.
        unsafe { cells.guard(row, tick) }.expect(NO_VALUE)
    }

    fn joining(world: &World) -> Self::Join {
        Seat::of::<T>(world)
    }

    #[inline]
    unsafe fn join<'a>(
        seat: &mut Self::Join,
        _entity: EntityId,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> Option<Mut<'a, T>> {
        // SAFETY: the caller's contract: each entity once, so no other reference to the value.
        unsafe {
            let find = |page| WritableCells::of(page, ctx);
            let (cells, row) = seat.on_page_of(metadata, ctx, find)?;
            cells.guard(row, ctx.tick)
        }
    }
}

impl<T: Component> WorldQuery for Option<&T> {
    type Item<'a> = Option<&'a T>;
    type Filter = ();
    type Columns = Cells<T>;
    type Join = Seat<Cells<T>>;

    fn type_ids() -> Vec<TypeId> {
        // An optional term does not narrow which pages match.
        Vec::new()
    }

    fn optional_type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn filter(_page: &ComponentPage, _since: Tick) {}

    #[inline]
    unsafe fn row_passes(_filter: &(), _row: usize) -> bool {
        true
    }

    unsafe fn columns(page: *mut ComponentPage, ctx: &FetchContext<'_>) -> Cells<T> {
        // SAFETY: the caller's contract.
        unsafe { <&T>::columns(page, ctx) }
    }

    #[inline]
    unsafe fn fetch<'a>(cells: &Cells<T>, row: usize, _tick: Tick) -> Option<&'a T> {
        // SAFETY: the caller's contract; the value is borrowed as the world is.
        unsafe { cells.at(row).map(|value| &*value) }
    }

    fn joining(world: &World) -> Self::Join {
        Seat::of::<T>(world)
    }

    #[inline]
    unsafe fn join<'a>(
        seat: &mut Self::Join,
        entity: EntityId,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> Option<Self::Item<'a>> {
        // SAFETY: the caller's contract. An entity without `T` passes, yielding `None`.
        Some(unsafe { <&T>::join(seat, entity, metadata, ctx) })
    }
}

impl<T: Component> WorldQuery for Option<&mut T> {
    type Item<'a> = Option<Mut<'a, T>>;
    type Filter = ();
    type Columns = WritableCells<T>;
    type Join = Seat<WritableCells<T>>;

    fn type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    fn optional_type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn mutable_type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn filter(_page: &ComponentPage, _since: Tick) {}

    #[inline]
    unsafe fn row_passes(_filter: &(), _row: usize) -> bool {
        true
    }

    unsafe fn columns(page: *mut ComponentPage, ctx: &FetchContext<'_>) -> WritableCells<T> {
        // SAFETY: the caller's contract.
        unsafe { WritableCells::of(page, ctx) }
    }

    #[inline]
    unsafe fn fetch<'a>(cells: &WritableCells<T>, row: usize, tick: Tick) -> Self::Item<'a> {
        // SAFETY: the caller's contract: each row once, so no other reference to the value.
        unsafe { cells.guard(row, tick) }
    }

    fn joining(world: &World) -> Self::Join {
        Seat::of::<T>(world)
    }

    #[inline]
    unsafe fn join<'a>(
        seat: &mut Self::Join,
        entity: EntityId,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> Option<Self::Item<'a>> {
        // SAFETY: the caller's contract. An entity without `T` passes, yielding `None`.
        Some(unsafe { <&mut T>::join(seat, entity, metadata, ctx) })
    }
}

// The entity id, read from the page's own entity list.
impl WorldQuery for EntityId {
    type Item<'a> = EntityId;
    type Filter = ();
    type Columns = *const EntityId;
    type Join = ();

    fn type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    fn filter(_page: &ComponentPage, _since: Tick) {}

    #[inline]
    unsafe fn row_passes(_filter: &(), _row: usize) -> bool {
        true
    }

    unsafe fn columns(page: *mut ComponentPage, _ctx: &FetchContext<'_>) -> *const EntityId {
        // SAFETY: the caller's contract.
        unsafe { (*page).entities.as_ptr() }
    }

    #[inline]
    unsafe fn fetch<'a>(entities: &*const EntityId, row: usize, _tick: Tick) -> Self::Item<'a> {
        // SAFETY: the caller's contract: `row` is a row of the page.
        unsafe { *entities.add(row) }
    }

    fn joining(_world: &World) {}

    #[inline]
    unsafe fn join<'a>(
        _join: &mut (),
        entity: EntityId,
        _metadata: &EntityMetadata,
        _ctx: &FetchContext<'_>,
    ) -> Option<Self::Item<'a>> {
        Some(entity)
    }
}
