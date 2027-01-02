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

//! `Without<T>`: the filter that excludes entities carrying `T`.

use khora_core::ecs::entity::EntityId;

use super::{FetchContext, HeldRows, Seat, WorldQuery};
use crate::ecs::entity::EntityMetadata;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{Component, ComponentKey, Tick, World};
use std::{any::TypeId, marker::PhantomData};

/// A `WorldQuery` filter that matches entities that do NOT have component `T`.
///
/// For example, `world.query::<(&Position, Without<Velocity>)>()` yields every
/// entity that has a `Position` but no `Velocity`.
pub struct Without<T: Component>(PhantomData<T>);

impl<T: Component> WorldQuery for Without<T> {
    type Item<'a> = ();
    type Filter = HeldRows;
    type Columns = ();
    type Join = Seat<(bool, HeldRows)>;

    fn type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    fn without_type_ids() -> Vec<TypeId> {
        vec![TypeId::of::<T>()]
    }

    fn filter(page: &ComponentPage, _since: Tick) -> HeldRows {
        HeldRows::of::<T>(page)
    }

    /// A page with a column of `T` never matches; a marker is asked of each row.
    #[inline]
    unsafe fn row_passes(held: &HeldRows, row: usize) -> bool {
        // SAFETY: the caller's contract.
        size_of::<T>() != 0 || !unsafe { held.holds(row) }
    }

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
        let holds = unsafe {
            let find = |page: *mut ComponentPage| {
                let whole = (*page).columns.contains_key(&ComponentKey::of::<T>());
                (whole, HeldRows::of::<T>(&*page))
            };
            seat.on_page_of(metadata, ctx, find)
                .is_some_and(|((whole, held), row)| *whole || held.holds(row))
        };
        !holds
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
