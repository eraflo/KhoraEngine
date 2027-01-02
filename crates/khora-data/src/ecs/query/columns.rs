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

use super::{cell_of, row_has, FetchContext, WorldQuery};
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

    fn type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn row_passes(page: &ComponentPage, row: usize, _since: Tick) -> bool {
        row_has::<T>(page, row)
    }

    unsafe fn fetch<'a>(
        page_ptr: *const ComponentPage,
        row_index: usize,
        _ctx: FetchContext<'_>,
    ) -> Self::Item<'a> {
        // SAFETY: the caller guarantees `page_ptr` points to a valid page.
        let page = unsafe { &*page_ptr };
        let (column, at) =
            cell_of::<T>(page, row_index).expect("the caller guarantees the row holds a `T`");
        let soa = column
            .as_any()
            .downcast_ref::<FieldSoaColumn<T>>()
            .expect("Soa<T> queried on a component that is not field-SoA stored");
        soa.get(at)
    }

    unsafe fn fetch_from_world<'a>(
        world: *const World,
        entity_id: EntityId,
        _ctx: FetchContext<'_>,
    ) -> Option<Self::Item<'a>> {
        // SAFETY: the caller guarantees `world` is valid.
        let world = unsafe { &*world };
        world.clone_component::<T>(entity_id)
    }
}
