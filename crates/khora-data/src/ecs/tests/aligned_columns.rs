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

//! Every column of a page holds one value per entity, whatever a component's code does.
//!
//! The hooks, `Clone` and `Drop` of a component are safe code anyone can
//! write: at worst a wrong one panics, never reaching another entity's value.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;

use khora_core::script::ScriptValue;

use super::runtime_components::{declare, field, patch, read};
use super::{Position, RenderId, SoaSpeed, Velocity};
use crate::ecs::{AnyVec, Component, ComponentKey, FieldKind, SemanticDomain, World};

/// A component whose push writes `N` rows instead of one.
#[derive(Debug, Clone, PartialEq)]
struct Pushes<const N: usize>(i32);
impl<const N: usize> Component for Pushes<N> {
    fn push_into_column(self, column: &mut dyn AnyVec) {
        let column = column.as_any_mut().downcast_mut::<Vec<Self>>();
        column.expect("its column").extend(vec![self; N]);
    }
}

/// A marker whose push writes `N` values instead of one.
#[derive(Debug, Clone, PartialEq)]
struct Marks<const N: usize>;
impl<const N: usize> Component for Marks<N> {
    fn push_into_column(self, column: &mut dyn AnyVec) {
        let column = column.as_any_mut().downcast_mut::<Vec<Self>>();
        column.expect("its values").extend(vec![self; N]);
    }
}

/// A component whose write empties its column.
#[derive(Debug, Clone, PartialEq)]
struct EmptiesOnWrite(i32);
impl Component for EmptiesOnWrite {
    fn set_in_column(self, column: &mut dyn AnyVec, _row: usize) {
        let column = column.as_any_mut().downcast_mut::<Vec<Self>>();
        column.expect("its column").clear();
    }
}

/// A component that panics once when armed, cloned or dropped. Each `N` is
/// another type, so another place in the order a page visits its columns.
struct Armed<const N: usize>(Arc<AtomicBool>);
impl<const N: usize> Armed<N> {
    fn fire(&self) {
        if self.0.swap(false, Ordering::Relaxed) {
            panic!("an armed component fires");
        }
    }
}
impl<const N: usize> Clone for Armed<N> {
    fn clone(&self) -> Self {
        self.fire();
        Self(Arc::clone(&self.0))
    }
}
impl<const N: usize> Drop for Armed<N> {
    fn drop(&mut self) {
        self.fire();
    }
}
impl<const N: usize> Component for Armed<N> {}

thread_local! {
    /// Whether this test's next clone of an [`ArmedMarker`] panics, and its next drop.
    static ARMED: [Cell<bool>; 2] = const { [Cell::new(false), Cell::new(false)] };
}

/// Which of an [`ArmedMarker`]'s own code panics once.
#[derive(Clone, Copy)]
enum Fires {
    Clone,
    Drop,
}

/// Makes the next clone or drop of an [`ArmedMarker`] of this test panic.
fn arm(fires: Fires) {
    ARMED.with(|armed| armed[fires as usize].set(true));
}

/// Panics if this test armed `fires`, disarming it; never while the test already fails.
fn fire(fires: Fires) {
    if !std::thread::panicking() && ARMED.with(|armed| armed[fires as usize].replace(false)) {
        panic!("an armed marker fires");
    }
}

/// A marker that panics once when armed, cloned or dropped.
#[derive(Debug, PartialEq)]
struct ArmedMarker;
impl Clone for ArmedMarker {
    fn clone(&self) -> Self {
        fire(Fires::Clone);
        Self
    }
}
impl Drop for ArmedMarker {
    fn drop(&mut self) {
        fire(Fires::Drop);
    }
}
impl Component for ArmedMarker {}

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);
    world.register_component::<RenderId>(SemanticDomain::Render);
    world
}

/// Runs `change`, which is to panic, and returns what it said.
fn panic_of(change: impl FnOnce()) -> String {
    let panic = catch_unwind(AssertUnwindSafe(change)).expect_err("it panics");
    match panic.downcast::<String>() {
        Ok(said) => *said,
        Err(panic) => panic
            .downcast_ref::<&str>()
            .map_or_else(String::new, |s| s.to_string()),
    }
}

/// Fails unless every column of every page holds one value per entity, and what `get`
/// says of each marker is what a query and the index of holders say.
fn assert_aligned(world: &World) {
    for page in &world.storage.pages {
        for (key, column) in &page.columns {
            assert_eq!(column.len(), page.entities.len(), "the column of {key:?}");
        }
    }
    assert_marked_alike::<ArmedMarker>(world);
    assert_marked_alike::<Marks<0>>(world);
    assert_marked_alike::<Marks<2>>(world);
}

/// Fails unless `get`, a query and the index of holders agree on who holds the marker `M`.
fn assert_marked_alike<M: Component>(world: &World) {
    let ordered = |mut entities: Vec<EntityId>| {
        entities.sort_by_key(|entity| entity.index);
        entities
    };
    let live = world.iter_entities();
    let read = ordered(live.filter(|e| world.get::<M>(*e).is_some()).collect());
    let queried = world.query::<(EntityId, &M)>().map(|(entity, _)| entity);
    assert_eq!(ordered(queried.collect()), read, "a query against `get`");
    let held = world.holders(ComponentKey::of::<M>());
    assert_eq!(ordered(held), read, "the holders against `get`");
}

fn refuses_a_push_of<C: Component>(name: &str, make: impl Fn() -> C) {
    let mut world = world();
    world.register_component::<C>(SemanticDomain::Spatial);

    let said = panic_of(|| {
        world.spawn((Position(1), make(), Velocity(1), RenderId(1)));
    });
    assert!(said.contains(name), "names the component: {said}");
    assert_aligned(&world);

    let holder = world.spawn((Position(2), Velocity(2)));
    let said = panic_of(|| {
        let _ = world.add_component(holder, make());
    });
    assert!(said.contains(name), "names the component: {said}");
    assert_aligned(&world);
    assert_eq!(world.get::<Position>(holder), Some(&Position(2)));
    assert_eq!(world.get::<Velocity>(holder), Some(&Velocity(2)));
    assert!(world.get::<C>(holder).is_none());
}

#[test]
fn a_push_that_writes_no_row_is_refused() {
    refuses_a_push_of("Pushes", || Pushes::<0>(1));
    refuses_a_push_of("Marks", || Marks::<0>);
}

#[test]
fn a_push_that_writes_two_rows_is_refused() {
    refuses_a_push_of("Pushes", || Pushes::<2>(1));
    refuses_a_push_of("Marks", || Marks::<2>);
}

/// Four entities on one page, the odd ones holding an [`ArmedMarker`].
fn armed_markers() -> (World, [EntityId; 4]) {
    let mut world = world();
    world.register_component::<ArmedMarker>(SemanticDomain::Spatial);
    let entities = [0, 1, 2, 3].map(|n| world.spawn((Position(n), RenderId(n))));
    for n in [1, 3] {
        let marked = world.add_component(entities[n], ArmedMarker);
        assert_eq!(marked, Ok(None), "the row stays, marked");
    }
    (world, entities)
}

/// Fails unless each of `entities` still holds its number, and the odd ones the marker.
fn assert_armed_markers(world: &World, entities: impl IntoIterator<Item = (usize, EntityId)>) {
    assert_aligned(world);
    for (n, entity) in entities {
        assert_eq!(world.get::<Position>(entity), Some(&Position(n as i32)));
        assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(n as i32)));
        let marked = world.get::<ArmedMarker>(entity).is_some();
        assert_eq!(marked, n % 2 == 1, "entity {n}'s marker");
    }
}

#[test]
fn a_migration_cut_short_by_the_clone_of_a_marker_moves_nothing() {
    let (mut world, entities) = armed_markers();
    arm(Fires::Clone);
    panic_of(|| {
        let _ = world.add_component(entities[1], Velocity(1));
    });
    assert!(world.get::<Velocity>(entities[1]).is_none());
    assert_armed_markers(&world, entities.into_iter().enumerate());

    // The page it was to join gives the next row nothing of its marker.
    world.add_component(entities[2], Velocity(2)).expect("new");
    world.add_component(entities[3], Velocity(3)).expect("new");
    assert_armed_markers(&world, entities.into_iter().enumerate());
}

#[test]
fn a_marker_whose_drop_panics_leaves_every_other_row_its_own() {
    let (mut world, entities) = armed_markers();
    arm(Fires::Drop);
    panic_of(|| {
        let _ = world.remove_component::<ArmedMarker>(entities[1]);
    });
    // Taken off or not, each road says the same of it.
    let others = || entities.into_iter().enumerate().filter(|(n, _)| *n != 1);
    assert_armed_markers(&world, others());

    arm(Fires::Drop);
    panic_of(|| {
        world.despawn(entities[3]);
    });
    assert!(!world.contains(entities[3]));
    while world.run_compaction(4) > 0 {}
    assert_armed_markers(&world, others().take(2));
    assert_eq!(world.query::<&Position>().count(), 3);
}

#[test]
fn a_query_over_a_column_cut_short_panics() {
    let mut world = world();
    world.register_component::<EmptiesOnWrite>(SemanticDomain::Spatial);
    let entity = world.spawn((Position(1), EmptiesOnWrite(1)));
    world.set_component(entity, EmptiesOnWrite(2));

    panic_of(|| {
        let _ = world.query::<&EmptiesOnWrite>().count();
    });
    panic_of(|| {
        let _ = world.query_mut::<&mut EmptiesOnWrite>().count();
    });
    assert!(world.get::<EmptiesOnWrite>(entity).is_none());
}

fn undoes_a_migration_cut_short<const N: usize>() {
    let mut world = world();
    world.register_component::<Armed<N>>(SemanticDomain::Spatial);
    let armed = Arc::new(AtomicBool::new(false));
    let entity = world.spawn((Position(1), RenderId(1), Armed::<N>(Arc::clone(&armed))));
    let other = world.spawn((Position(2), Velocity(2), Armed::<N>(Arc::clone(&armed))));

    armed.store(true, Ordering::Relaxed);
    panic_of(|| {
        let _ = world.add_component(entity, Velocity(1));
    });
    assert_aligned(&world);
    assert_eq!(world.get::<Position>(entity), Some(&Position(1)));
    assert!(world.get::<Velocity>(entity).is_none());

    // The page the row was to join takes the next one as though nothing happened.
    let next = world.spawn((Position(3), Velocity(3), Armed::<N>(armed)));
    assert_eq!(world.get::<Position>(next), Some(&Position(3)));
    assert_eq!(world.get::<Velocity>(other), Some(&Velocity(2)));
    assert_eq!(world.get::<Velocity>(next), Some(&Velocity(3)));
}

#[test]
fn a_migration_cut_short_by_a_clone_leaves_no_value_behind() {
    undoes_a_migration_cut_short::<0>();
    undoes_a_migration_cut_short::<1>();
    undoes_a_migration_cut_short::<2>();
    undoes_a_migration_cut_short::<3>();
    undoes_a_migration_cut_short::<4>();
    undoes_a_migration_cut_short::<5>();
}

fn undoes_every_kind_of_column<const N: usize>() {
    let mut world = world();
    world.register_component::<Armed<N>>(SemanticDomain::Spatial);
    world.register_component::<SoaSpeed>(SemanticDomain::Spatial);
    let fields = vec![
        field("count", FieldKind::Int, ScriptValue::Int(0)),
        field("text", FieldKind::Value, ScriptValue::Str(String::new())),
    ];
    let note = declare(&mut world, "Note", SemanticDomain::Spatial, fields);
    let armed = Arc::new(AtomicBool::new(false));
    let speed = |n: i32| SoaSpeed { x: n as f32 };
    let mut entities = Vec::new();
    for n in 0..3 {
        let entity = world.spawn((speed(n), Armed::<N>(Arc::clone(&armed))));
        let values = patch(&[
            ("count", ScriptValue::Int(n.into())),
            ("text", ScriptValue::Str(format!("note {n}"))),
        ]);
        world
            .add_runtime_component(entity, note, &values)
            .expect("added");
        entities.push(entity);
    }

    world
        .add_component(entities[0], Position(0))
        .expect("added");
    armed.store(true, Ordering::Relaxed);
    panic_of(|| {
        let _ = world.add_component(entities[1], Position(1));
    });
    assert_aligned(&world);
    world
        .add_component(entities[2], Position(2))
        .expect("added");

    for (n, &entity) in entities.iter().enumerate() {
        let text = ScriptValue::Str(format!("note {n}"));
        assert_eq!(read(&world, entity, note, "text"), Some(text));
        let count = ScriptValue::Int(n as i64);
        assert_eq!(read(&world, entity, note, "count"), Some(count));
        assert_eq!(
            world.clone_component::<SoaSpeed>(entity),
            Some(speed(n as i32))
        );
    }
}

#[test]
fn a_migration_cut_short_is_undone_in_split_and_declared_columns() {
    undoes_every_kind_of_column::<0>();
    undoes_every_kind_of_column::<1>();
    undoes_every_kind_of_column::<2>();
    undoes_every_kind_of_column::<3>();
    undoes_every_kind_of_column::<4>();
    undoes_every_kind_of_column::<5>();
}

fn finishes_a_despawn_cut_short<const N: usize>() {
    let mut world = world();
    world.register_component::<Armed<N>>(SemanticDomain::Spatial);
    let armed = Arc::new(AtomicBool::new(false));
    let entities: Vec<EntityId> = (0..4)
        .map(|n| {
            let armed = Armed::<N>(Arc::clone(&armed));
            world.spawn((Position(n), Velocity(n), RenderId(n), armed))
        })
        .collect();

    armed.store(true, Ordering::Relaxed);
    panic_of(|| {
        world.despawn(entities[0]);
    });
    assert_aligned(&world);
    while world.run_compaction(4) > 0 {}
    assert_aligned(&world);

    assert!(!world.contains(entities[0]));
    for (n, &entity) in entities.iter().enumerate().skip(1) {
        let n = n as i32;
        assert_eq!(world.get::<Position>(entity), Some(&Position(n)));
        assert_eq!(world.get::<Velocity>(entity), Some(&Velocity(n)));
        assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(n)));
    }
    assert_eq!(world.query::<&Position>().count(), 3);
}

#[test]
fn a_despawn_cut_short_by_a_drop_keeps_every_other_entity_its_values() {
    finishes_a_despawn_cut_short::<0>();
    finishes_a_despawn_cut_short::<1>();
    finishes_a_despawn_cut_short::<2>();
    finishes_a_despawn_cut_short::<3>();
    finishes_a_despawn_cut_short::<4>();
    finishes_a_despawn_cut_short::<5>();
}
