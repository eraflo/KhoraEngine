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

//! `Soa<T>`: a query over a field-split component, yielding each row by value.

use khora_core::ecs::entity::EntityId;

use super::{FetchContext, HeldRows, WorldQuery};
use crate::ecs::entity::EntityMetadata;
use crate::ecs::ComponentKey;
use crate::ecs::{pages::page::ComponentPage, FieldSoaColumn, SoaLayout, Tick, World};
use std::{any::TypeId, marker::PhantomData};

/// A query that reads a field-SoA component **by value**.
///
/// A field-SoA component (`#[component(layout = "soa")]`) has no contiguous `T`
/// to borrow, so each row is gathered into an owned `T`. For bulk work over
/// the fields, use [`World::for_each_soa_column_mut`] instead.
///
/// [`World::for_each_soa_column_mut`]: crate::ecs::World::for_each_soa_column_mut
pub struct Soa<T: SoaLayout>(PhantomData<T>);

impl<T: SoaLayout> WorldQuery for Soa<T> {
    type Item<'a> = T;
    type Filter = HeldRows;
    type Columns = *const FieldSoaColumn<T>;
    type Join = ();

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

    unsafe fn columns(
        page: *mut ComponentPage,
        _ctx: &FetchContext<'_>,
    ) -> *const FieldSoaColumn<T> {
        // SAFETY: the caller's contract.
        let column = unsafe { (*page).columns.get(&ComponentKey::of::<T>()) };
        let column = column.and_then(|column| column.as_any().downcast_ref());
        column.expect("`Soa<T>` queried on a component that is not field-SoA stored")
    }

    #[inline]
    unsafe fn fetch<'a>(
        column: &*const FieldSoaColumn<T>,
        row: usize,
        _tick: Tick,
    ) -> Self::Item<'a> {
        // SAFETY: the caller's contract: nothing writes the column while the query reads it.
        unsafe { (**column).get(row) }
    }

    fn joining(_world: &World) {}

    unsafe fn join<'a>(
        _join: &mut (),
        entity: EntityId,
        _metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> Option<Self::Item<'a>> {
        // SAFETY: the caller's contract.
        unsafe { (*ctx.world).clone_component::<T>(entity) }
    }
}
