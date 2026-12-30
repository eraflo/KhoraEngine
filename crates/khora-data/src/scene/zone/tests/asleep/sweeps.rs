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

//! The ids asleep that nothing names, given back; and all that can name one.

use std::collections::{BTreeMap, HashSet};

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};
use crate::scene::SleepSweep;

/// What a guard is told to do.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
enum ZoneOrder {
    #[default]
    Rest,
    Follow(EntityId),
}

/// Entities named inside other values: a list of options, a pair, a map and a variant.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct ZoneWatch {
    posts: Vec<Option<EntityId>>,
    relief: Option<(u32, EntityId)>,
    by_name: BTreeMap<String, EntityId>,
    order: ZoneOrder,
}

/// Whom one sees at the moment: no save holds it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial, provenance = Runtime)]
struct ZoneSight {
    seen: Option<EntityId>,
}

/// Declares the component `name` with one field, `held`, of `kind`.
fn declare(
    world: &mut World,
    name: &str,
    kind: FieldKind,
    default: ScriptValue,
    provenance: ComponentProvenance,
) {
    let held = PackedField {
        name: "held".to_owned(),
        kind,
        default,
    };
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: name.to_owned(),
        domain: SemanticDomain::Script,
        provenance,
        resumable: false,
        layout: PackedLayout::new(vec![held]).expect("a valid layout"),
    });
    declared.unwrap_or_else(|error| panic!("`{name}` registers: {error}"));
}

/// Gives `entity` the declared component `name`, holding `value`.
#[track_caller]
fn give(world: &mut World, entity: EntityId, name: &str, value: ScriptValue) {
    let key = world.components().key_named(name).expect("declared");
    let value = ScriptValue::Struct(vec![("held".to_owned(), value)]);
    let given = world.add_runtime_component(entity, key, &value);
    given.expect("it takes the value");
}

/// Searches `trip`'s world and `sheets`, all written, and gives back what nothing names.
#[track_caller]
fn sweep<'s>(trip: &mut Trip, sheets: impl IntoIterator<Item = &'s Arc<ZoneSheet>>) -> usize {
    let sheets: Vec<Arc<ZoneSheet>> = sheets.into_iter().cloned().collect();
    for sheet in &sheets {
        sheet.write().expect("it is written");
    }
    let sweep = SleepSweep::of(&mut trip.world, sheets);
    sweep.run();
    sweep.give_back(&mut trip.world)
}

/// A game each of whose entities names one door of zone 1, every way a value can; the last of
/// zone 2 names one too, and two doors are named by no one but their own zone.
struct Watched {
    trip: Trip,
    /// The doors named, by who names each.
    named: Vec<(&'static str, EntityId)>,
    /// The doors no one names outside their zone.
    unnamed: [EntityId; 2],
    /// The one in zone 2 that names a door.
    guard: EntityId,
    sheets: [Arc<ZoneSheet>; 2],
}

/// How many doors zone 1 has.
const DOORS: u64 = 12;

fn watched() -> Watched {
    let mut trip = Trip::default();
    trip.open(zone(1), &doors(DOORS), None);
    trip.open(zone(2), &doors(1), None);
    let nowhere = trip
        .world
        .nowhere_entity()
        .expect("reserved from the start");
    let no_one = ScriptValue::Entity(nowhere);
    let authored = ComponentProvenance::Authored;
    for (name, kind, default, provenance) in [
        ("Aim", FieldKind::Entity, no_one.clone(), authored),
        ("Memory", FieldKind::Value, ScriptValue::Null, authored),
        (
            "Glance",
            FieldKind::Entity,
            no_one,
            ComponentProvenance::Runtime,
        ),
    ] {
        declare(&mut trip.world, name, kind, default, provenance);
    }

    let mut left = (1..=DOORS).map(|n| trip.at(zone(1), n)).collect::<Vec<_>>();
    let unnamed = [left.remove(0), left.remove(0)];
    trip.point(unnamed[0], unnamed[1]);
    let guard = trip.at(zone(2), 1);
    let door = left.remove(0);
    trip.point(guard, door);
    let mut named = vec![("another zone's", door)];
    let mut name_next = |way: &'static str, name: &dyn Fn(&mut World, EntityId, EntityId)| {
        let (holder, door) = (trip.world.spawn(Name::new(way)), left.remove(0));
        name(&mut trip.world, holder, door);
        named.push((way, door));
    };
    let add = |world: &mut World, holder, watch: ZoneWatch| {
        world.add_component(holder, watch).expect("new");
    };
    name_next("a field", &|world, holder, door| {
        let lock = ZoneLock { key: Some(door) };
        world.add_component(holder, lock).expect("new");
    });
    name_next("an option in a list", &|world, holder, door| {
        let posts = vec![None, Some(door), None];
        add(
            world,
            holder,
            ZoneWatch {
                posts,
                ..Default::default()
            },
        );
    });
    name_next("a pair in an option", &|world, holder, door| {
        let relief = Some((3, door));
        add(
            world,
            holder,
            ZoneWatch {
                relief,
                ..Default::default()
            },
        );
    });
    name_next("a map", &|world, holder, door| {
        let by_name = BTreeMap::from([("north".to_owned(), door)]);
        add(
            world,
            holder,
            ZoneWatch {
                by_name,
                ..Default::default()
            },
        );
    });
    name_next("a variant", &|world, holder, door| {
        let order = ZoneOrder::Follow(door);
        add(
            world,
            holder,
            ZoneWatch {
                order,
                ..Default::default()
            },
        );
    });
    name_next("a component no save holds", &|world, holder, door| {
        let sight = ZoneSight { seen: Some(door) };
        world.add_component(holder, sight).expect("new");
    });
    name_next("a script's entity", &|world, holder, door| {
        give(world, holder, "Aim", ScriptValue::Entity(door));
    });
    name_next("a script's nested value", &|world, holder, door| {
        let list = ScriptValue::Array(vec![ScriptValue::Null, ScriptValue::Entity(door)]);
        let value = ScriptValue::Struct(vec![("posts".to_owned(), list)]);
        give(world, holder, "Memory", value);
    });
    name_next("a script's entity no save holds", &|world, holder, door| {
        give(world, holder, "Glance", ScriptValue::Entity(door));
    });
    assert!(left.is_empty(), "each door is named, or known not to be");

    let first = Arc::new(trip.leave(zone(1), &doors(DOORS)));
    let second = Arc::new(trip.leave(zone(2), &doors(1)));
    Watched {
        trip,
        named,
        unnamed,
        guard,
        sheets: [first, second],
    }
}

/// **An id asleep that no value names is given back**, and one that any does is kept: whatever
/// holds the name, however deep, saved or not, and a zone left as well.
#[test]
fn an_id_named_by_no_one_is_given_back() {
    let Watched {
        mut trip,
        named,
        unnamed,
        guard,
        sheets,
    } = watched();
    let forgotten = [unnamed[0], unnamed[1], guard];

    assert_eq!(sweep(&mut trip, &sheets), forgotten.len());

    for (way, door) in &named {
        assert!(trip.world.is_asleep(*door), "named by {way}");
    }
    for entity in forgotten {
        trip.assert_dead(entity, "named by no one");
    }
    let known = [1, 2].map(|n| trip.world.known_as(known_in(zone(1), n)));
    assert_eq!(known, [None; 2]);
    let made: HashSet<EntityId> = (0..100).map(|_| trip.world.spawn(())).collect();
    for entity in forgotten {
        assert!(!made.contains(&entity), "{entity:?} is given again");
        let serves = made.iter().any(|one| one.index == entity.index);
        assert!(serves, "the index of {entity:?} serves again");
    }
    for (way, door) in &named {
        let taken = made.iter().any(|one| one.index == door.index);
        assert!(!taken, "the index of the one named by {way} is given");
    }
    assert_eq!(
        sweep(&mut trip, &sheets),
        0,
        "nothing more is named by no one"
    );
}

/// **A zone whose ids were partly given back is found whole**: the named come back under their
/// ids, the others under new ones, and those that named them there still do.
#[test]
fn a_zone_partly_given_back_is_found_whole() {
    let Watched {
        mut trip,
        named,
        unnamed,
        guard,
        sheets,
    } = watched();
    sweep(&mut trip, &sheets);
    for _ in 0..20 {
        trip.world.spawn(());
    }

    assert_eq!(trip.open(zone(1), &doors(DOORS), Some(&sheets[0])), []);
    assert_eq!(trip.open(zone(2), &doors(1), Some(&sheets[1])), []);

    let there: Vec<EntityId> = (1..=DOORS).map(|n| trip.at(zone(1), n)).collect();
    let distinct: HashSet<EntityId> = there.iter().copied().collect();
    assert_eq!(distinct.len(), there.len());
    for (n, (way, door)) in named.iter().enumerate() {
        assert_eq!(there[n + 2], *door, "named by {way}");
    }
    assert!(!there.contains(&unnamed[0]) && !there.contains(&unnamed[1]));
    assert_eq!(trip.named_by(there[0]), Some(there[1]));
    for (n, door) in there.iter().enumerate() {
        assert_eq!(trip.x(*door), (n + 1) as f32);
    }
    let again = trip.at(zone(2), 1);
    assert_ne!(again, guard);
    assert_eq!(trip.named_by(again), Some(named[0].1));
}

/// **A search is done once run**, on whichever thread.
#[test]
fn a_sweep_is_done_once_run_on_any_thread() {
    let mut trip = Trip::default();
    trip.open(zone(1), &doors(3), None);
    let sheet = Arc::new(trip.leave(zone(1), &doors(3)));
    sheet.write().expect("it is written");
    let sweep = SleepSweep::of(&mut trip.world, vec![sheet]);
    assert!(!sweep.is_done());

    let filed = sweep.clone();
    std::thread::scope(|scope| {
        scope.spawn(move || filed.run());
    });

    assert!(sweep.is_done(), "whoever filed it knows");
    assert_eq!(sweep.give_back(&mut trip.world), 3);
}

/// **An id fallen asleep since the search began is kept**: nobody asked who names it.
#[test]
fn an_id_fallen_asleep_since_a_sweep_began_is_kept() {
    let mut trip = Trip::default();
    for n in [1, 2] {
        trip.open(zone(n), &doors(3), None);
    }
    let late = [1, 2, 3].map(|n| trip.at(zone(2), n));
    // Named from a zone alive as the search begins, and left before it ends.
    let door = trip.at(zone(1), 2);
    trip.point(late[0], door);
    let first = Arc::new(trip.leave(zone(1), &doors(3)));
    first.write().expect("it is written");

    let sweep = SleepSweep::of(&mut trip.world, vec![first]);
    let second = trip.leave(zone(2), &doors(3));
    sweep.run();

    assert_eq!(sweep.give_back(&mut trip.world), 2);
    assert!(late.iter().all(|one| trip.world.is_asleep(*one)));
    assert!(trip.world.is_asleep(door));
    trip.open(zone(2), &doors(3), Some(&second));
    assert_eq!([1, 2, 3].map(|n| trip.at(zone(2), n)), late);
    assert_eq!(trip.named_by(late[0]), Some(door));
}

/// **An entity awake since the search began is given back to no one**: it lives, though
/// nothing names it.
#[test]
fn an_entity_awake_since_a_sweep_began_lives_on() {
    let mut trip = Trip::default();
    trip.open(zone(1), &doors(3), None);
    let there = [1, 2, 3].map(|n| trip.at(zone(1), n));
    let sheet = Arc::new(trip.leave(zone(1), &doors(3)));
    sheet.write().expect("it is written");
    let sweep = SleepSweep::of(&mut trip.world, vec![Arc::clone(&sheet)]);
    sweep.run();
    trip.open(zone(1), &doors(3), Some(&sheet));

    assert_eq!(sweep.give_back(&mut trip.world), 0, "none sleeps");

    assert_eq!([1, 2, 3].map(|n| trip.at(zone(1), n)), there);
    trip.assert_given_to_no_one(&there, 40, "alive");
}

/// **A search the world went back during gives nothing back**: whom it asked about is not whom
/// the world holds.
#[test]
fn a_sweep_the_world_went_back_during_gives_nothing_back() {
    let mut trip = Trip::default();
    let key = trip.make("Key");
    trip.open(zone(1), &doors(3), None);
    let there = [1, 2, 3].map(|n| trip.at(zone(1), n));
    trip.point(key, there[1]);
    let sheet = Arc::new(trip.leave(zone(1), &doors(3)));
    sheet.write().expect("it is written");
    trip.world.lay_sheet();
    // The key names nothing any more: as the search reads it, no door is named.
    assert!(trip.world.set_component(key, ZoneLock::default()));
    let sweep = SleepSweep::of(&mut trip.world, vec![Arc::clone(&sheet)]);
    sweep.run();

    trip.world.wipe_sheet().expect("one is laid");

    assert_eq!(sweep.give_back(&mut trip.world), 0);
    assert!(there.iter().all(|one| trip.world.is_asleep(*one)));
    trip.assert_given_to_no_one(&there, 40, "asleep");
    trip.open(zone(1), &doors(3), Some(&sheet));
    assert_eq!(trip.named_by(key), Some(trip.at(zone(1), 2)));
    assert_eq!(trip.named_by(key), Some(there[1]));
}

/// **A zone forgotten is asleep no more**: every id of it still kept is given back, its names
/// are no one's, and those awake live on.
#[test]
fn a_sheet_forgotten_gives_back_the_ids_still_asleep() {
    let mut trip = Trip::default();
    let key = trip.make("Key");
    for n in [1, 2] {
        trip.open(zone(n), &doors(3), None);
    }
    let there = [1, 2, 3].map(|n| trip.at(zone(1), n));
    trip.point(key, there[0]);
    let [first, second] = [1, 2].map(|n| trip.leave(zone(n), &doors(3)));

    first.forget(&mut trip.world);
    first.forget(&mut trip.world);

    for door in there {
        trip.assert_dead(door, "forgotten");
    }
    let known = [1, 2, 3].map(|n| trip.world.known_as(known_in(zone(1), n)));
    assert_eq!(known, [None; 3]);
    let made: Vec<EntityId> = (0..100).map(|_| trip.world.spawn(())).collect();
    for door in there {
        let serves = made.iter().any(|one| one.index == door.index);
        assert!(serves && !made.contains(&door), "the index of {door:?}");
    }
    trip.open(zone(2), &doors(3), Some(&second));
    let awake = [1, 2, 3].map(|n| trip.at(zone(2), n));
    second.forget(&mut trip.world);
    assert!(awake.iter().all(|one| trip.world.contains(*one)));
}
