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

//! The ids of a zone taken out: held back for it, given to no one, and given back once it
//! is forgotten.

use super::*;
use crate::ecs::tests::photo::relaid_note;
use crate::ecs::tests::sheets::assert_every_index_serves;
use crate::ecs::tests::sheets::entity_ids::assert_none_is_given;

#[test]
fn an_id_taken_out_is_given_to_no_one() {
    let Town {
        mut world, first, ..
    } = town(8);
    let gone = world.spawn(Position(1));
    assert!(world.despawn(gone));
    let before = Seen::of(&world);
    let out = world.take_zone_out(zone(1));
    assert_none_is_given(&mut world, &first, 40);
    // A frame's end takes back what no one spent.
    world.release_unspent();
    assert_none_is_given(&mut world, &first, 40);
    maintain(&mut world, 4);

    let made: Vec<EntityId> = world.iter_entities().collect();
    let made: Vec<EntityId> = (made.into_iter())
        .filter(|entity| !before.beings.contains_key(&number(*entity)))
        .collect();
    put_in(&mut world, out);
    let after = Seen::of(&world);
    assert_eq!(after.without(&made), before, "back under their ids");
}

#[test]
fn a_zone_forgotten_gives_its_ids_back() {
    let Town {
        mut world, first, ..
    } = town(8);
    let left = Seen::of(&world).without(&first);
    let slots = world.entities.slots();
    let out = world.take_zone_out(zone(1));
    world.forget_zone(out);
    assert_eq!(Seen::of(&world), left, "forgetting changes no one");
    assert_eq!(world.zones().collect::<Vec<_>>(), [(zone(2), HOUSEHOLD)]);

    let made: HashSet<EntityId> = (0..200).map(|n| world.spawn(Position(n))).collect();
    assert_eq!(made.len(), 200, "an id is given twice");
    for entity in &first {
        assert!(!made.contains(entity), "{entity:?} names another entity");
        assert!(!world.contains(*entity));
        let again = made.iter().any(|made| made.index == entity.index);
        assert!(again, "the index of {entity:?} serves again");
    }
    assert!(world.entities.slots() < slots + 200 - HOUSEHOLD + 32);
}

/// Put back in, its entities are like any other: despawned, their indices serve.
#[test]
fn a_zone_put_in_then_despawned_leaves_every_index_to_serve() {
    let Town {
        mut world, first, ..
    } = town(8);
    let out = world.take_zone_out(zone(1));
    put_in(&mut world, out);
    for entity in &first {
        assert!(world.despawn(*entity), "{entity:?} is alive");
        assert!(!world.contains(*entity));
    }
    assert_eq!(world.zones().collect::<Vec<_>>(), [(zone(2), HOUSEHOLD)]);
    assert_every_index_serves(&mut world, "put in, then despawned");
}

/// Reads all `out` says of itself.
fn read(out: &DetachedZone) -> (ZoneId, usize, bool, Vec<EntityId>) {
    (out.zone(), out.len(), out.is_empty(), entities_of(out))
}

/// Fails unless `world` refuses `out`, changes nothing, and hands it back whole.
#[track_caller]
fn assert_refused(world: &mut World, out: DetachedZone, context: &str) -> DetachedZone {
    let (before, zone) = (Seen::of(world), read(&out));
    let epochs = |world: &World| SemanticDomain::ALL.map(|domain| world.domain_epoch(domain));
    let then = epochs(world);
    let out = put_in_refused(world, out);
    assert_eq!(read(&out), zone, "{context}: handed back");
    assert_eq!(Seen::of(world), before, "{context}: the world");
    assert_eq!(epochs(world), then, "{context}: nothing to look at");
    assert_zones_agree(world, context);
    out
}

#[test]
fn a_detached_zone_is_refused_when_it_no_longer_fits() {
    for rows in LAYOUTS {
        // Two worlds made alike: the ids of one name entities of the other.
        let (mut town_a, mut town_b) = (town(rows), town(rows));
        let (world, other) = (&mut town_a.world, &mut town_b.world);
        let before = Seen::of(world);
        let out = world.take_zone_out(zone(1));
        let out = assert_refused(other, out, "another world's");
        let theirs = other.take_zone_out(zone(1));
        let out = assert_refused(other, out, "another world's, its own out");
        put_in(other, theirs);
        put_in(world, out);
        assert_eq!(Seen::of(world), before, "refused elsewhere, whole at home");

        let sheet = world.lay_sheet();
        let out = world.take_zone_out(zone(1));
        assert_eq!(world.wipe_sheet().expect("laid").sheet, sheet);
        assert_eq!(Seen::of(world), before, "its entities are back");
        let out = assert_refused(world, out, "its ids live again");
        world.forget_zone(out);
        assert_eq!(Seen::of(world), before, "they are no longer its own");

        let out = world.take_zone_out(zone(1));
        world
            .relayout(town_a.cast.note, relaid_note())
            .expect("relaid");
        let out = assert_refused(world, out, "its components changed");
        let left = Seen::of(world);
        world.forget_zone(out);
        assert_eq!(Seen::of(world), left);
        assert_eq!(world.zones().count(), 1);
    }
}

/// Its ids name this world's own entities, and stay held where it came from.
#[test]
fn forgetting_a_zone_of_another_world_frees_nothing() {
    let (mut here, mut there) = (town(8), town(8));
    let before = Seen::of(&here.world);
    let out = there.world.take_zone_out(zone(1));
    assert_eq!(entities_of(&out), here.first, "the same ids in both");
    here.world.forget_zone(out);
    assert_eq!(Seen::of(&here.world), before);
    let living: Vec<EntityId> = here.world.iter_entities().collect();
    assert_none_is_given(&mut here.world, &living, 20);
    assert_none_is_given(&mut there.world, &there.first, 20);
}
