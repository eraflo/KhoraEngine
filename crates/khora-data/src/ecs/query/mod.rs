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

use khora_core::ecs::entity::EntityId;

use crate::ecs::{entity::EntityMetadata, pages::page::ComponentPage, Component, Tick, World};
use std::any::TypeId;

mod cells;
mod changed;
mod columns;
mod components;
mod cursor;
mod fetch_context;
mod read;
mod seat;
mod walk;
mod without;
mod write;

pub(crate) use cells::{Cells, HeldRows, WritableCells};
pub use changed::Changed;
pub use columns::Soa;
pub use fetch_context::FetchContext;
pub(crate) use fetch_context::Writable;
pub use read::Query;
pub(crate) use seat::Seat;
pub use walk::QueryMode;
pub(crate) use walk::QueryWalk;
pub use without::Without;
pub use write::QueryMut;

/// A term of a `World` query: a component reference, `EntityId`, a filter, or a tuple of terms.
///
/// What a term needs of a page is found once, when the query comes to it, then used for each row.
/// See the book: concepts/ecs.md, "Queries and SoA versus AoSoA".
pub trait WorldQuery {
    /// The item the query yields, such as `(&'a Position, Mut<'a, Velocity>)`.
    type Item<'a>;

    /// What tells which rows of one page pass.
    type Filter: Copy;

    /// Where the items of one page are.
    type Columns: Copy;

    /// Where the term finds its component of each entity, for a query that joins.
    type Join;

    /// Returns the sorted components a matching page must hold.
    fn type_ids() -> Vec<TypeId>;

    /// Returns every component the items reach, once per term that reaches it.
    ///
    /// Not deduplicated, so a query naming one component twice can be told apart.
    fn accessed_type_ids() -> Vec<TypeId> {
        let mut ids = Self::type_ids();
        ids.extend(Self::optional_type_ids());
        ids
    }

    /// Returns the sorted components a matching page must not hold.
    fn without_type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    /// Returns the components read by `Option` terms.
    ///
    /// They do not constrain which pages match; their domains say which page to read them from.
    fn optional_type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    /// Returns the components this query writes (`&mut T`, `Option<&mut T>`).
    ///
    /// [`World::query_mut`] makes them the writable terms, whose guards stamp what they write.
    fn mutable_type_ids() -> Vec<TypeId> {
        Vec::new()
    }

    /// Returns `false` if no row of `page` can pass this query's filters.
    ///
    /// Asked of a Native iteration's driver pages only; a term without a
    /// column on the page passes it.
    fn page_passes(_page: &ComponentPage, _since: Tick) -> bool {
        true
    }

    /// Returns what tells which rows of `page` pass, judged from the page alone.
    fn filter(page: &ComponentPage, since: Tick) -> Self::Filter;

    /// Returns whether row `row` of the page `filter` is of passes this query's filters.
    ///
    /// Asked of a Native iteration's live driver rows only; elsewhere
    /// [`admits`](Self::admits) judges.
    ///
    /// # Safety
    ///
    /// The page `filter` is of is valid, and no row of it moved since.
    unsafe fn row_passes(filter: &Self::Filter, row: usize) -> bool;

    /// Returns where the items of `page` are; a writable term makes its column the page's own.
    ///
    /// # Safety
    ///
    /// `page` is a page of `ctx`'s world, writable if a term writes, and matches the query.
    unsafe fn columns(page: *mut ComponentPage, ctx: &FetchContext<'_>) -> Self::Columns;

    /// Returns the item of row `row` of the page `columns` is of, which passed the filters.
    ///
    /// # Safety
    ///
    /// The world of `columns` is borrowed for `'a`, exclusively if a term writes, no row of the
    /// page moved since, and each row is fetched once.
    unsafe fn fetch<'a>(columns: &Self::Columns, row: usize, tick: Tick) -> Self::Item<'a>;

    /// Returns what a query over `world` joins each entity with.
    fn joining(world: &World) -> Self::Join;

    /// Returns whether the filter keeps the live entity `metadata` is of.
    ///
    /// Every term is asked before any is joined: one that writes touches no entity a filter
    /// leaves out.
    ///
    /// # Safety
    ///
    /// As [`join`](Self::join)'s.
    #[inline]
    unsafe fn admits(
        _join: &mut Self::Join,
        _metadata: &EntityMetadata,
        _ctx: &FetchContext<'_>,
    ) -> bool {
        true
    }

    /// Returns the item of the live `entity`, its component found through `metadata`.
    ///
    /// `None` when the entity does not hold it. A filter has judged in [`admits`](Self::admits).
    ///
    /// # Safety
    ///
    /// `ctx` is of a world borrowed for `'a`, exclusively if a term writes; `join` was made for
    /// it, `metadata` is the entity's there, and each entity is joined once.
    unsafe fn join<'a>(
        join: &mut Self::Join,
        entity: EntityId,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
    ) -> Option<Self::Item<'a>>;
}

// A tuple of terms, up to twelve.
macro_rules! impl_query_tuple {
    ($($Q:ident),*) => {
        impl<$($Q: WorldQuery),*> WorldQuery for ($($Q,)*) {
            type Item<'a> = ($($Q::Item<'a>,)*);
            type Filter = ($($Q::Filter,)*);
            type Columns = ($($Q::Columns,)*);
            type Join = ($($Q::Join,)*);

            fn type_ids() -> Vec<TypeId> {
                let mut ids = Vec::new();
                $(ids.extend($Q::type_ids());)*
                ids.sort();
                ids.dedup();
                ids
            }

            fn without_type_ids() -> Vec<TypeId> {
                let mut ids = Vec::new();
                $(ids.extend($Q::without_type_ids());)*
                ids.sort();
                ids.dedup();
                ids
            }

            fn optional_type_ids() -> Vec<TypeId> {
                let mut ids = Vec::new();
                $(ids.extend($Q::optional_type_ids());)*
                ids.sort();
                ids.dedup();
                ids
            }

            fn mutable_type_ids() -> Vec<TypeId> {
                let mut ids = Vec::new();
                $(ids.extend($Q::mutable_type_ids());)*
                ids.sort();
                ids.dedup();
                ids
            }

            fn accessed_type_ids() -> Vec<TypeId> {
                let mut ids = Vec::new();
                $(ids.extend($Q::accessed_type_ids());)*
                ids
            }

            fn page_passes(page: &ComponentPage, since: Tick) -> bool {
                $($Q::page_passes(page, since))&&*
            }

            fn filter(page: &ComponentPage, since: Tick) -> Self::Filter {
                ($($Q::filter(page, since),)*)
            }

            #[inline]
            #[allow(non_snake_case)]
            unsafe fn row_passes(filter: &Self::Filter, row: usize) -> bool {
                let ($($Q,)*) = filter;
                // SAFETY: each term's contract is the tuple's, which the caller upholds.
                true $(&& unsafe { $Q::row_passes($Q, row) })*
            }

            unsafe fn columns(page: *mut ComponentPage, ctx: &FetchContext<'_>) -> Self::Columns {
                // SAFETY: each term's contract is the tuple's, which the caller upholds.
                ($(unsafe { $Q::columns(page, ctx) },)*)
            }

            #[inline]
            #[allow(non_snake_case)]
            unsafe fn fetch<'a>(
                columns: &Self::Columns,
                row: usize,
                tick: Tick,
            ) -> Self::Item<'a> {
                let ($($Q,)*) = columns;
                // SAFETY: each term's contract is the tuple's, which the caller upholds.
                ($(unsafe { $Q::fetch($Q, row, tick) },)*)
            }

            fn joining(world: &World) -> Self::Join {
                ($($Q::joining(world),)*)
            }

            #[inline]
            #[allow(non_snake_case)]
            unsafe fn admits(
                join: &mut Self::Join,
                metadata: &EntityMetadata,
                ctx: &FetchContext<'_>,
            ) -> bool {
                let ($($Q,)*) = join;
                // SAFETY: each term's contract is the tuple's, which the caller upholds.
                true $(&& unsafe { $Q::admits($Q, metadata, ctx) })*
            }

            #[inline]
            #[allow(non_snake_case)]
            unsafe fn join<'a>(
                join: &mut Self::Join,
                entity: EntityId,
                metadata: &EntityMetadata,
                ctx: &FetchContext<'_>,
            ) -> Option<Self::Item<'a>> {
                let ($($Q,)*) = join;
                // SAFETY: each term's contract is the tuple's, which the caller upholds.
                Some(($(unsafe { $Q::join($Q, entity, metadata, ctx) }?,)*))
            }
        }
    };
}

impl_query_tuple!(Q1);

impl_query_tuple!(Q1, Q2);

impl_query_tuple!(Q1, Q2, Q3);

impl_query_tuple!(Q1, Q2, Q3, Q4);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10, Q11);

impl_query_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10, Q11, Q12);

/// A query that only reads: what a `&World` may hand out.
///
/// [`World::query`](crate::ecs::World::query) takes `&self`, so it must never
/// yield a `&mut` into the world — two such queries could alias it, and a
/// `&mut T` made from a shared borrow is undefined behavior whatever the code
/// around it does. Writing goes through `query_mut`, which takes `&mut self`.
///
/// # Safety
///
/// Implement only for a query whose items give read access alone, and whose
/// `fetch` and `join` never write through the pointer they get.
///
/// ```
/// # use khora_data::ecs::{Transform, World};
/// let mut world = World::new();
/// // Reading through a shared borrow, writing through an exclusive one.
/// for _transform in world.query::<&Transform>() {}
/// for mut transform in world.query_mut::<&mut Transform>() {
///     *transform = Transform::default();
/// }
/// ```
///
/// ```compile_fail
/// # use khora_data::ecs::{Transform, World};
/// let world = World::new();
/// // A `&mut` term through a shared borrow: refused at compile time.
/// for transform in world.query::<&mut Transform>() {
///     *transform = Transform::default();
/// }
/// ```
pub unsafe trait ReadOnlyWorldQuery: WorldQuery {}

// SAFETY: `&T` reads one component and hands out a shared reference.
unsafe impl<T: Component> ReadOnlyWorldQuery for &T {}
// SAFETY: the same, or nothing.
unsafe impl<T: Component> ReadOnlyWorldQuery for Option<&T> {}
// SAFETY: an id is copied out of the page's entity list.
unsafe impl ReadOnlyWorldQuery for EntityId {}
// SAFETY: a filter yields nothing and only tests the entity's metadata.
unsafe impl<T: Component> ReadOnlyWorldQuery for without::Without<T> {}
// SAFETY: a filter yields nothing and only reads the ticks of `T`'s column.
unsafe impl<T: Component> ReadOnlyWorldQuery for changed::Changed<T> {}
// SAFETY: a field-SoA read clones the component out of its columns.
unsafe impl<T: crate::ecs::SoaLayout> ReadOnlyWorldQuery for columns::Soa<T> {}

macro_rules! impl_read_only_tuple {
    ($($Q:ident),*) => {
        // SAFETY: a tuple reads only if every term reads only.
        unsafe impl<$($Q: ReadOnlyWorldQuery),*> ReadOnlyWorldQuery for ($($Q,)*) {}
    };
}

impl_read_only_tuple!(Q1);
impl_read_only_tuple!(Q1, Q2);
impl_read_only_tuple!(Q1, Q2, Q3);
impl_read_only_tuple!(Q1, Q2, Q3, Q4);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10, Q11);
impl_read_only_tuple!(Q1, Q2, Q3, Q4, Q5, Q6, Q7, Q8, Q9, Q10, Q11, Q12);
