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

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;

use khora_core::script::ScriptValue;

use super::runtime_components::{declare, field, patch, read};
use super::{Position, RenderId, SoaSpeed, Velocity};
use crate::ecs::{AnyVec, Component, FieldKind, SemanticDomain, World};

/// A component whose push writes `N` rows instead of one.
#[derive(Debug, Clone, PartialEq)]
struct Pushes<const N: usize>;
impl<const N: usize> Component for Pushes<N> {
    fn push_into_column(self, column: &mut dyn AnyVec) {
        let column = column.as_any_mut().downcast_mut::<Vec<Self>>();
        column.expect("its column").extend(vec![self; N]);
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

/// Fails unless every column of every page holds one value per entity.
fn assert_aligned(world: &World) {
    for page in &world.storage.pages {
        for (key, column) in &page.columns {
            assert_eq!(column.len(), page.entities.len(), "the column of {key:?}");
        }
    }
}

fn refuses_a_push_of<const N: usize>() {
    let mut world = world();
    world.register_component::<Pushes<N>>(SemanticDomain::Spatial);

    let said = panic_of(|| {
        world.spawn((Position(1), Pushes::<N>, Velocity(1), RenderId(1)));
    });
    assert!(said.contains("Pushes"), "names the component: {said}");
    assert_aligned(&world);

    let holder = world.spawn((Position(2), Velocity(2)));
    let said = panic_of(|| {
        let _ = world.add_component(holder, Pushes::<N>);
    });
    assert!(said.contains("Pushes"), "names the component: {said}");
    assert_aligned(&world);
    assert_eq!(world.get::<Position>(holder), Some(&Position(2)));
    assert_eq!(world.get::<Velocity>(holder), Some(&Velocity(2)));
    assert!(world.get::<Pushes<N>>(holder).is_none());
}

#[test]
fn a_push_that_writes_no_row_is_refused() {
    refuses_a_push_of::<0>();
}

#[test]
fn a_push_that_writes_two_rows_is_refused() {
    refuses_a_push_of::<2>();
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
