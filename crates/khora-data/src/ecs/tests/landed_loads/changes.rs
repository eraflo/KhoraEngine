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

//! What the observers of a component see of a load that landed since they ran.

use super::*;
use crate::ecs::{Changed, Component, ComponentKey, Tick};

/// Returns whose `T` a reader that ran at `since` sees as changed.
fn changed<T: Component>(world: &World, since: Tick) -> BTreeSet<(u32, u32)> {
    let changed = world.query::<(EntityId, Changed<T>)>().since(since);
    changed.map(|(entity, ())| number(entity)).collect()
}

/// Has the world's observers run, and returns when they did.
fn observe_all(world: &mut World) -> Tick {
    let ran = world.begin_run();
    world.end_run();
    ran
}

/// Watches what the tests ask of.
fn watch(world: &mut World) {
    for key in [
        ComponentKey::of::<LandedCargo>(),
        ComponentKey::of::<LandedMark>(),
        ComponentKey::of::<Children>(),
    ] {
        world.observe(key);
    }
}

/// Returns those of `entities` that `holds` says yes to.
fn those(
    all: &Holdings,
    entities: &[EntityId],
    holds: fn(&Holding) -> bool,
) -> BTreeSet<(u32, u32)> {
    let mut these = numbers(entities);
    these.retain(|one| holds(&all[one]));
    these
}

/// Lands a family of twelve in a world of `game` entities, its observers having run between
/// its reading and its landing, and checks what each sees.
#[track_caller]
fn assert_seen(game: u32, into: Option<ZoneId>, watched_first: bool) {
    let context = format!("{game} there, into {into:?}, watched first: {watched_first}");
    let mut world = World::new();
    world.set_zone_layout(8);
    if watched_first {
        watch(&mut world);
    }
    stock(&mut world, 0, game);
    let load = prepared(&world, &family_of(12), into);
    if !watched_first {
        watch(&mut world);
    }
    let ran = observe_all(&mut world);
    assert_eq!(changed::<LandedCargo>(&world, ran), BTreeSet::new());
    let epochs = |world: &World| {
        [SemanticDomain::Spatial, SemanticDomain::Render].map(|one| world.domain_epoch(one))
    };
    let before = epochs(&world);

    let landed = land(&mut world, load);

    let all = holdings(&world);
    let cargo = those(&all, &landed, |one| one.cargo.is_some());
    assert_eq!(cargo.len(), 12, "{context}");
    assert_eq!(changed::<LandedCargo>(&world, ran), cargo, "{context}");
    let marked = those(&all, &landed, |one| one.marked);
    assert_eq!(marked.len(), 3, "{context}");
    assert_eq!(changed::<LandedMark>(&world, ran), marked, "{context}");
    let parents = those(&all, &landed, |one| !one.children.is_empty());
    assert_eq!(parents.len(), 1, "{context}");
    assert_eq!(changed::<Children>(&world, ran), parents, "{context}");
    let after = epochs(&world);
    assert!(
        before[0] != after[0] && before[1] != after[1],
        "{context}: a domain that gained rows says so"
    );

    let ran = observe_all(&mut world);
    maintain(&mut world, 3);
    let seen = changed::<LandedCargo>(&world, ran);
    assert_eq!(seen, BTreeSet::new(), "{context}: seen once");
}

#[test]
fn what_lands_is_seen_as_changed() {
    assert_seen(0, None, true);
    // The game's rows are on the page some of them join.
    assert_seen(6, None, true);
    assert_seen(6, Some(zone(1)), true);
}

/// What was read before anyone watched is watched all the same.
#[test]
fn what_lands_is_seen_by_who_came_after_it_was_read() {
    assert_seen(0, None, false);
    assert_seen(6, Some(zone(1)), false);
}
