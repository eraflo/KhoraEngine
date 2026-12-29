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

//! What is left of a load that does not land: its ids given back, its values dropped once, and
//! nothing in the world.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::tests::runtime_components::declare;
use crate::ecs::{FieldKind, PackedField};
use crate::scene::record::ReportKind;
use crate::scene::snapshot::{prepare_snapshot_with, write_snapshot};
use crate::scene::{prepare_game_with, Applied};

thread_local! {
    /// How many drops of a [`Glass`] succeed before one panics.
    static SPARED: Cell<Option<usize>> = const { Cell::new(None) };
}

/// A number whose drop panics when told to.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct Glass(u32);

impl Drop for Glass {
    fn drop(&mut self) {
        let spared = SPARED.get();
        SPARED.set(spared.and_then(|spared| spared.checked_sub(1)));
        assert_ne!(spared, Some(0), "a glass is dropped");
    }
}

/// What a level that breaks as it is given up is made of.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct LandedGlass(Glass);

/// Gives `load` up, one way or another.
type GivenUp = fn(Prepared, &mut World);

/// Prepares a load for a world, without it.
type Preparer<'l> = &'l dyn Fn(&World) -> Prepared;

/// Returns the indices of `entities`.
fn indices(entities: impl IntoIterator<Item = EntityId>) -> BTreeSet<u32> {
    entities.into_iter().map(|entity| entity.index).collect()
}

#[test]
fn a_built_load_dropped_gives_its_ids_back() {
    let level = family_of(8);
    let ways: [(&str, GivenUp); 2] = [
        ("dropped", |load, _| drop(load)),
        ("abandoned", |load, world| load.abandon(world)),
    ];
    for (how, give_up) in ways {
        for into in [None, Some(zone(1))] {
            let context = format!("{how}, into {into:?}");
            let mut world = World::new();
            stock(&mut world, 0, 3);
            let before = holdings(&world);
            let there = values_alive();

            let load = prepared(&world, &level, into);
            let held = indices(load.reserved());
            assert_eq!(held.len(), 8, "{context}");
            assert_eq!(values_alive() - there, 16, "{context}: a value of each");
            give_up(load, &mut world);

            assert_eq!(values_alive(), there, "{context}: each value dropped once");
            assert_eq!(holdings(&world), before, "{context}: the world");
            assert_eq!(world.zones().count(), 0, "{context}");
            let hold = world.hold_reservations();
            let next = indices((0..8).map(|_| hold.reserve()));
            assert_eq!(next, held, "{context}: the next ids reserved");
            drop(hold);
            assert_every_index_serves(&mut world, &context);
        }
    }
}

/// Returns a world holding a family of eight and a component it declares.
fn declaring() -> World {
    let mut world = World::new();
    let made = stock(&mut world, 100, 8);
    let ember = PackedField {
        name: "heat".to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(1),
    };
    let ember = declare(&mut world, "Ember", SemanticDomain::Physics, vec![ember]);
    let lit = world.add_runtime_component(made[0], ember, &ScriptValue::Struct(Vec::new()));
    lit.expect("new");
    world
}

/// Whichever way it was prepared: a scene, a game, a snapshot or an opening.
#[test]
fn a_built_load_for_another_world_adds_nothing() {
    let source = declaring();
    let level = capture_world(&source).expect("captures");
    let snapshot = Arc::new(write_snapshot(&source, &NoStamps).expect("writes"));
    drop(source);
    let ways: [(&str, Preparer<'_>); 4] = [
        ("a scene", &|world| prepared(world, &level, None)),
        ("a game", &|world| {
            let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
            prepare_game_with(&catalog, hold, level.clone()).expect("prepares")
        }),
        ("a snapshot", &|world| {
            let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
            prepare_snapshot_with(&catalog, hold, Arc::clone(&snapshot)).expect("prepares")
        }),
        ("an opening", &|world| {
            prepared(world, &level, Some(zone(1)))
        }),
    ];
    for (what, prepare) in ways {
        let mut elsewhere = World::new();
        // Its own live entities have the very ids the load holds in the other.
        let mut world = World::new();
        stock(&mut world, 0, 8);
        let before = holdings(&world);
        let generation = world.components().generation();
        let there = values_alive();
        let load = prepare(&elsewhere);

        let Applied { entities, report } = load.commit(&mut world, Identity::Keep);

        assert_eq!(entities, [], "{what}");
        let said = report.entries.last().map(|entry| &entry.kind);
        let refused = matches!(said, Some(ReportKind::NotLoaded { .. }));
        assert!(refused, "{what}: {said:?}");
        assert_eq!(holdings(&world), before, "{what}: the world");
        assert_eq!(world.zones().count(), 0, "{what}");
        assert_eq!(world.components().generation(), generation, "{what}");
        assert_eq!(world.components().key_named("Ember"), None, "{what}");
        assert_eq!(values_alive(), there, "{what}: each value dropped once");
        assert_eq!(elsewhere.entity_count(), 0, "{what}: where it was prepared");
        assert_every_index_serves(&mut elsewhere, what);
        assert_every_index_serves(&mut world, what);
    }
}

#[test]
fn a_load_one_id_of_which_is_no_longer_held_back_adds_nothing() {
    let level = family_of(8);
    for into in [None, Some(zone(1))] {
        let mut world = World::new();
        stock(&mut world, 0, 6);
        let before = holdings(&world);
        let there = values_alive();
        let load = prepared(&world, &level, into);
        world.settle_reservations();
        world.release_reserved(load.reserved()[5]);

        let Applied { entities, report } = load.commit(&mut world, Identity::Keep);

        assert_eq!(entities, [], "into {into:?}");
        let said = report.entries.last().map(|entry| &entry.kind);
        let refused = matches!(said, Some(ReportKind::NotLoaded { .. }));
        assert!(refused, "into {into:?}: {said:?}");
        assert_eq!(holdings(&world), before, "into {into:?}: the world");
        assert_pages_keep_their_zones(&world, "nothing landed");
        assert_eq!(world.active_zone(), None, "into {into:?}");
        assert_eq!(
            values_alive(),
            there,
            "into {into:?}: each value dropped once"
        );
    }
}

#[test]
fn a_load_whose_value_panics_as_it_is_dropped_gives_its_ids_back() {
    let level = level(|world| {
        for n in 0..4 {
            world.spawn((LandedGlass(Glass(n)), LandedLabel(n.into())));
        }
    });
    let ways: [(&str, GivenUp); 3] = [
        ("dropped", |load, _| drop(load)),
        ("abandoned", |load, world| load.abandon(world)),
        ("out of date", |load, world| {
            declare(world, "Unrelated", SemanticDomain::Script, Vec::new());
            load.commit(world, Identity::Keep);
        }),
    ];
    for (how, give_up) in ways {
        for spared in 0..4 {
            let context = format!("{how}, broken after {spared} drops");
            let mut world = World::new();
            stock(&mut world, 0, 3);
            let before = holdings(&world);
            let there = values_alive();
            let load = prepared(&world, &level, None);
            let held = indices(load.reserved());

            SPARED.set(Some(spared));
            let broken = catch_unwind(AssertUnwindSafe(|| give_up(load, &mut world)));
            SPARED.set(None);

            assert!(broken.is_err(), "{context}");
            assert_eq!(holdings(&world), before, "{context}: the world");
            assert_eq!(values_alive(), there, "{context}: the other values");
            let hold = world.hold_reservations();
            let next = indices((0..4).map(|_| hold.reserve()));
            assert_eq!(next, held, "{context}: the next ids reserved");
            drop(hold);
            let load = prepared(&world, &level, None);
            assert_eq!(land(&mut world, load).len(), 4, "{context}: asked again");
            assert_every_index_serves(&mut world, &context);
        }
    }
}
