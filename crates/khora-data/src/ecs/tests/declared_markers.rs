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

//! Markers whose component changes while the world runs: a declared one given fields, left
//! without any or moved to another domain, and one whose clone or drop panics.
//!
//! See the book: concepts/ecs.md, "Markers".

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;

use super::query_driver::{id, sorted};
use super::runtime_components::{declare, field, layout, patch, read};
use super::tick_invariants::Rng;
use super::{Position, Velocity};
use crate::ecs::packed::PackedColumn;
use crate::ecs::{Component, ComponentKey, FieldKind, SemanticDomain, Tick, World};

/// The domains a declared component of these tests moves between.
const DOMAINS: [SemanticDomain; 3] = [
    SemanticDomain::Spatial,
    SemanticDomain::Audio,
    SemanticDomain::Script,
];

/// Places on the bare `entity`, in one call as a load does, a `Position` and the declared
/// `keys`, each with its defaults.
fn place(world: &mut World, entity: EntityId, position: i32, keys: &[ComponentKey]) {
    let place = ComponentKey::of::<Position>();
    let mut signature = keys.to_vec();
    signature.push(place);
    signature.sort();
    let placed = world.place_row(entity, signature, |rows| {
        let column = rows.column_mut(place).expect("given");
        Position(position).push_into_column(column);
        for key in keys {
            let column = rows.column_mut(*key).expect("given");
            let column = column.as_any_mut().downcast_mut::<PackedColumn>();
            column.expect("declared").push_defaults();
        }
    });
    assert!(placed, "{entity:?} is bare");
}

#[test]
fn an_entity_is_placed_with_a_marker_that_left_the_domain_of_its_page() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    let frozen = declare(&mut world, "Frozen", SemanticDomain::Spatial, Vec::new());
    let first = world.spawn(Position(1));
    world
        .add_runtime_component(first, frozen, &ScriptValue::Unit)
        .expect("Frozen attaches");
    world
        .move_component_domain(frozen, SemanticDomain::Audio)
        .expect("declared");

    let second = world.spawn(());
    place(&mut world, second, 2, &[frozen]);
    let bare = world.spawn(Position(3));

    for (entity, position) in [(first, 1), (second, 2), (bare, 3)] {
        assert_eq!(world.get::<Position>(entity), Some(&Position(position)));
    }
    assert!(world.row(second, frozen).is_some());
    assert_eq!(world.holders(frozen).len(), 2);
}

#[test]
fn guards_over_one_marker_are_written_while_all_are_held() {
    for watched in [true, false] {
        let mut world = World::new();
        world.register_component::<Position>(SemanticDomain::Spatial);
        world.register_component::<Fuse>(SemanticDomain::Spatial);
        let key = ComponentKey::of::<Fuse>();
        if watched {
            world.observe(key);
        }
        let entities = [0, 1, 2, 3].map(|n| world.spawn(Position(n)));
        for entity in &entities[..3] {
            world.add_component(*entity, Fuse::new()).expect("new");
        }
        let since = world.current_tick();
        world.end_run();

        let [first, second, third, bare] = world.get_many_mut::<Fuse, 4>(entities);
        assert!(bare.is_none());
        let mut held = [first, second, third].map(|guard| guard.expect("marked"));
        *held[2] = Fuse::new();
        *held[0] = Fuse::new();
        let written = sorted(world.holders_changed_since(key, since).into_iter().map(id));
        let expected = if watched {
            vec![id(entities[0]), id(entities[2])]
        } else {
            entities[..3].iter().map(|entity| id(*entity)).collect()
        };
        assert_eq!(written, expected, "watched: {watched}");

        let mut held: Vec<_> = world.query_mut::<(&mut Fuse, &mut Position)>().collect();
        assert_eq!(held.len(), 3);
        for (fuse, position) in held.iter_mut().rev() {
            **fuse = Fuse::new();
            position.0 += 10;
        }
        drop(held);
        let numbers = entities.map(|entity| world.get::<Position>(entity).map(|p| p.0));
        assert_eq!(numbers, [Some(10), Some(11), Some(12), Some(3)]);
        drop(world);
        assert_eq!(ALIVE.get(), 0, "every value is dropped once");
    }
}

// --- a model of random changes ---

thread_local! {
    /// The [`Fuse`]s of this test alive now.
    static ALIVE: Cell<i64> = const { Cell::new(0) };
    /// How many clones and drops of a [`Fuse`] are left before one panics.
    static LIT: Cell<Option<usize>> = const { Cell::new(None) };
}

/// A marker counted while alive, whose clone or drop panics once lit.
#[derive(Debug)]
struct Fuse;

impl Fuse {
    fn new() -> Self {
        ALIVE.set(ALIVE.get() + 1);
        Self
    }

    fn burn() {
        let left = LIT.get();
        LIT.set(left.and_then(|left| left.checked_sub(1)));
        if left == Some(0) && !std::thread::panicking() {
            panic!("a fuse burnt out");
        }
    }
}

impl Clone for Fuse {
    fn clone(&self) -> Self {
        Self::burn();
        Self::new()
    }
}

impl Drop for Fuse {
    fn drop(&mut self) {
        ALIVE.set(ALIVE.get() - 1);
        Self::burn();
    }
}

impl Component for Fuse {}

/// What an entity of [`Churn`] holds.
#[derive(Debug, Default, Clone, PartialEq)]
struct Held {
    position: Option<i32>,
    velocity: Option<i32>,
    fuse: bool,
    /// Of each declared component, its `depth` and the tick it was last written at.
    declared: [Option<(i64, u64)>; 2],
}

/// Random changes of two declared components and of what is beside them.
struct Churn {
    world: World,
    keys: [ComponentKey; 2],
    /// Whether each declared component has its field now.
    deep: [bool; 2],
    live: Vec<(EntityId, Held)>,
    rng: Rng,
    /// Whether the declared components are watched, so their ticks are exact.
    watched: bool,
    /// How many changes a panic cut short.
    cut_short: usize,
}

impl Churn {
    fn new(seed: u64) -> Self {
        let mut world = World::new();
        world.register_component::<Position>(SemanticDomain::Spatial);
        world.register_component::<Velocity>(SemanticDomain::Spatial);
        world.register_component::<Fuse>(SemanticDomain::Spatial);
        let keys = ["Frozen", "Hidden"]
            .map(|name| declare(&mut world, name, SemanticDomain::Spatial, Vec::new()));
        let watched = seed.is_multiple_of(2);
        if watched {
            for key in keys {
                world.observe(key);
            }
        }
        Self {
            world,
            keys,
            deep: [false; 2],
            live: Vec::new(),
            rng: Rng::new(seed),
            watched,
            cut_short: 0,
        }
    }

    /// The value a declared component is attached with: its field's default, or no field.
    fn default_depth(&self, which: usize) -> i64 {
        if self.deep[which] {
            7
        } else {
            0
        }
    }

    fn step(&mut self, value: i32) -> String {
        let now = self.world.current_tick().0;
        let operation = self.rng.below(24);
        if operation < 4 || self.live.is_empty() {
            return self.spawn(value, now);
        }
        let at = self.rng.below(self.live.len());
        let which = self.rng.below(2);
        let key = self.keys[which];
        let entity = self.live[at].0;
        match operation {
            4..=8 => {
                let default = self.default_depth(which);
                let held = &mut self.live[at].1.declared[which];
                if held.take().is_some() {
                    assert!(self.world.remove_component_by_key(entity, key));
                    format!("take off {which}")
                } else {
                    self.world
                        .add_runtime_component(entity, key, &ScriptValue::Unit)
                        .expect("not held");
                    *held = Some((default, now));
                    format!("put on {which}")
                }
            }
            9 => {
                if let Some(depth) = self.live[at].1.declared[which].as_mut() {
                    if self.deep[which] {
                        let depth_of = patch(&[("depth", ScriptValue::Int(value.into()))]);
                        let ScriptValue::Struct(fields) = &depth_of else {
                            unreachable!("a patch is a struct");
                        };
                        let mut row = self.world.row_mut(entity, key).expect("held");
                        row.write_fields(&[(0, &fields[0].1)]).expect("an int fits");
                        *depth = (value.into(), now);
                    }
                }
                format!("write {which}")
            }
            10 | 11 => {
                self.deep[which] = !self.deep[which];
                let fields = if self.deep[which] {
                    vec![field("depth", FieldKind::Int, ScriptValue::Int(7))]
                } else {
                    Vec::new()
                };
                let report = self.world.relayout(key, layout(fields)).expect("declared");
                let default = self.default_depth(which);
                let mut holders = 0;
                for (_, held) in &mut self.live {
                    if let Some(depth) = held.declared[which].as_mut() {
                        *depth = (default, now);
                        holders += 1;
                    }
                }
                let lost = if self.deep[which] { 0 } else { holders };
                assert_eq!(report.lost.len(), lost, "a value lost by each holder");
                format!("relay out {which}: {}", self.deep[which])
            }
            12 | 13 => {
                let domain = DOMAINS[self.rng.below(DOMAINS.len())];
                self.world
                    .move_component_domain(key, domain)
                    .expect("declared");
                format!("move {which} to {domain:?}")
            }
            14..=16 => self.toggle_beside(at, value),
            17 | 18 => {
                let lit = (self.rng.below(2) == 0).then(|| self.rng.below(2));
                self.change(at, lit, |world, entity, held| {
                    if held.fuse {
                        world.remove_component::<Fuse>(entity).expect("held");
                    } else {
                        world.add_component(entity, Fuse::new()).expect("not held");
                    }
                    held.fuse = !held.fuse;
                });
                "toggle a fuse".to_owned()
            }
            19 | 20 => {
                let (entity, _) = self.live.swap_remove(at);
                let lit = (self.rng.below(2) == 0).then_some(0);
                self.guarded(lit, |world| {
                    world.despawn(entity);
                });
                assert!(!self.world.contains(entity));
                format!("despawn {entity:?}")
            }
            21 => {
                let lit = (self.rng.below(2) == 0).then(|| self.rng.below(3));
                self.guarded(lit, |world| {
                    world.run_compaction(2);
                });
                "compact".to_owned()
            }
            _ => {
                self.world.end_run();
                "end a run".to_owned()
            }
        }
    }

    fn toggle_beside(&mut self, at: usize, value: i32) -> String {
        let lit = (self.rng.below(3) == 0).then(|| self.rng.below(2));
        let velocity = self.rng.below(2) == 0;
        self.change(at, lit, |world, entity, held| {
            let present = if velocity {
                held.velocity
            } else {
                held.position
            };
            match (velocity, present) {
                (true, Some(_)) => {
                    world.remove_component::<Velocity>(entity).expect("held");
                }
                (true, None) => {
                    world.add_component(entity, Velocity(value)).expect("new");
                }
                (false, Some(_)) => {
                    world.remove_component::<Position>(entity).expect("held");
                }
                (false, None) => {
                    world.add_component(entity, Position(value)).expect("new");
                }
            }
            let next = present.is_none().then_some(value);
            if velocity {
                held.velocity = next;
            } else {
                held.position = next;
            }
        });
        "toggle data".to_owned()
    }

    /// Runs `change` on the entity at `at`, cut short or not: its `Held` is then what it was,
    /// or what the change makes it.
    fn change(
        &mut self,
        at: usize,
        lit: Option<usize>,
        change: impl FnOnce(&mut World, EntityId, &mut Held),
    ) {
        let (entity, before) = self.live[at].clone();
        let mut after = before.clone();
        self.guarded(lit, |world| change(world, entity, &mut after));
        let fuse = self.world.get::<Fuse>(entity).is_some();
        let position = self.world.get::<Position>(entity).map(|p| p.0);
        let velocity = self.world.get::<Velocity>(entity).map(|v| v.0);
        let found = Held {
            position,
            velocity,
            fuse,
            ..before.clone()
        };
        let changed = usize::from(found.position != before.position)
            + usize::from(found.velocity != before.velocity)
            + usize::from(found.fuse != before.fuse);
        assert!(changed <= 1, "{before:?} became {found:?}");
        self.live[at].1 = found;
    }

    /// Runs `change`, a fuse burning out after `lit` clones and drops.
    fn guarded(&mut self, lit: Option<usize>, change: impl FnOnce(&mut World)) {
        LIT.set(lit);
        let world = &mut self.world;
        let ran = catch_unwind(AssertUnwindSafe(|| change(world)));
        LIT.set(None);
        if ran.is_err() {
            assert!(lit.is_some(), "only a fuse panics");
            self.cut_short += 1;
        }
    }

    fn spawn(&mut self, value: i32, now: u64) -> String {
        let entity = match self.rng.below(3) {
            0 => self.world.spawn((Position(value), Fuse::new())),
            1 => self.world.spawn((Position(value), Velocity(value))),
            _ => self.world.spawn(()),
        };
        let mut held = Held {
            position: self.world.get::<Position>(entity).map(|p| p.0),
            velocity: self.world.get::<Velocity>(entity).map(|v| v.0),
            fuse: self.world.get::<Fuse>(entity).is_some(),
            ..Held::default()
        };
        let mut how = "spawn";
        if held.position.is_none() {
            let given = self.rng.below(4);
            let wanted = [given & 1 != 0, given & 2 != 0];
            let keys: Vec<ComponentKey> = (0..2)
                .filter(|which| wanted[*which])
                .map(|which| self.keys[which])
                .collect();
            place(&mut self.world, entity, value, &keys);
            held.position = Some(value);
            held.declared =
                [0, 1].map(|which: usize| wanted[which].then(|| (self.default_depth(which), now)));
            how = "place";
        }
        self.live.push((entity, held));
        format!("{how} {entity:?}")
    }

    fn check(&mut self, context: &str) {
        let world = &self.world;
        for (entity, held) in &self.live {
            let found = Held {
                position: world.get::<Position>(*entity).map(|p| p.0),
                velocity: world.get::<Velocity>(*entity).map(|v| v.0),
                fuse: world.get::<Fuse>(*entity).is_some(),
                declared: held.declared,
            };
            assert_eq!(&found, held, "{context}: {entity:?}");
        }
        for (which, key) in self.keys.into_iter().enumerate() {
            let holds = |held: &Held| held.declared[which].is_some();
            for (entity, held) in &self.live {
                assert_eq!(
                    world.row(*entity, key).is_some(),
                    holds(held),
                    "{context}: {entity:?} and {which}"
                );
                let depth = held.declared[which].filter(|_| self.deep[which]);
                let depth = depth.map(|(depth, _)| ScriptValue::Int(depth));
                assert_eq!(read(world, *entity, key, "depth"), depth, "{context}");
            }
            let of = |keep: &dyn Fn(&Held) -> bool| {
                let kept = self.live.iter().filter(|(_, held)| keep(held));
                sorted(kept.map(|(entity, _)| id(*entity)))
            };
            let holders = sorted(world.holders(key).into_iter().map(id));
            assert_eq!(holders, of(&holds), "{context}: the holders of {which}");
            let rows = sorted(world.declared_rows(key).into_iter().map(|(e, _)| id(e)));
            assert_eq!(rows, of(&holds), "{context}: the rows of {which}");

            let since = self.rng.below(world.current_tick().0 as usize + 1) as u64;
            let written = |held: &Held| held.declared[which].is_some_and(|(_, at)| at > since);
            let found = world.holders_changed_since(key, Tick(since));
            let found = sorted(found.into_iter().map(id));
            let expected = of(&written);
            if self.watched {
                assert_eq!(found, expected, "{context}: {which} written since {since}");
            } else {
                let missed = expected.iter().find(|entity| !found.contains(entity));
                assert_eq!(missed, None, "{context}: {which} written since {since}");
            }
        }
        let fuses = world.query::<(EntityId, &Fuse)>().map(|(e, _)| id(e));
        let lit = self.live.iter().filter(|(_, held)| held.fuse);
        assert_eq!(
            sorted(fuses),
            sorted(lit.map(|(entity, _)| id(*entity))),
            "{context}"
        );
        self.check_pages(context);
    }

    /// Checks that each page's columns, marks and ticks agree with its rows, and that each
    /// `Fuse` alive is the value of one mark.
    fn check_pages(&self, context: &str) {
        let mut fuses = 0;
        for (page_id, page) in self.world.storage.pages.iter().enumerate() {
            let rows = page.row_count();
            for column in page.columns.values() {
                assert_eq!(column.len(), rows, "{context}: a column of page {page_id}");
            }
            for (key, marker) in &page.markers {
                let marked = (0..rows).filter(|row| marker.holds(*row)).count();
                assert_eq!(marked, marker.count(), "{context}: the marks of {page_id}");
                assert_eq!(marker.values.len(), marked, "{context}: its values");
                assert!(!(rows..rows + 64).any(|row| marker.holds(row)));
                if *key == ComponentKey::of::<Fuse>() {
                    fuses += marked as i64;
                }
            }
            for ticks in page.ticks.values() {
                let kept = ticks.rows.as_ref().map(Vec::len);
                assert!(kept.is_none_or(|kept| kept == rows), "{context}: ticks");
            }
        }
        assert_eq!(ALIVE.get(), fuses, "{context}: a value for each mark");
    }
}

#[test]
fn changing_markers_match_a_model() {
    let mut cut_short = 0;
    for seed in 1..=12 {
        let mut churn = Churn::new(seed);
        for step in 0..250 {
            let done = churn.step(step);
            churn.check(&format!("seed {seed}, step {step}, {done}"));
        }
        cut_short += churn.cut_short;
        drop(churn);
        assert_eq!(ALIVE.get(), 0, "seed {seed}: every value is dropped once");
    }
    assert!(cut_short > 50, "{cut_short} changes cut short by a panic");
}
