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

//! A child is of its parent's zone, wherever it is hung.

use super::*;

/// Fails unless every one of `entities` is of `zone`.
#[track_caller]
fn assert_all_of(world: &World, entities: &[EntityId], zone: Option<ZoneId>, context: &str) {
    for entity in entities {
        assert_eq!(world.zone_of(*entity), zone, "{context}: {entity:?}");
    }
}

/// Makes a chain of `depth` entities of `zone`, each the parent of the next.
fn chain(world: &mut World, zone: Option<ZoneId>, depth: i32) -> Vec<EntityId> {
    world.set_active_zone(zone);
    let made: Vec<EntityId> = (0..depth).map(|n| world.spawn(Position(n))).collect();
    for pair in made.windows(2) {
        assert!(world.set_parent(pair[1], Some(pair[0])));
    }
    world.set_active_zone(None);
    made
}

#[test]
fn a_child_follows_its_parents_zone() {
    let (mut world, _) = empty_world();
    let first = chain(&mut world, Some(zone(1)), 1)[0];
    let second = chain(&mut world, Some(zone(2)), 2)[1];
    let of_the_game = chain(&mut world, None, 1)[0];
    let tree = chain(&mut world, None, 6);
    let values = |world: &World| -> Vec<Option<i32>> {
        let places = tree.iter().map(|entity| world.get::<Position>(*entity));
        places.map(|place| place.map(|place| place.0)).collect()
    };
    let before = values(&world);

    let moves = [
        ("to a zone", first, Some(zone(1))),
        ("between zones", second, Some(zone(2))),
        ("to the game", of_the_game, None),
    ];
    for (context, parent, zone) in moves {
        assert!(world.set_parent(tree[0], Some(parent)), "{context}");
        assert_all_of(&world, &tree, zone, context);
        assert_eq!(values(&world), before, "{context}: their values");
        assert_zones_agree(&world, context);
    }

    // A branch alone, the tree it leaves staying where it is.
    assert!(world.set_parent(tree[3], Some(second)));
    assert_all_of(&world, &tree[..3], None, "the tree a branch left");
    assert_all_of(&world, &tree[3..], Some(zone(2)), "the branch");
}

#[test]
fn a_parent_refused_leaves_the_zones_as_they_are() {
    let (mut world, _) = empty_world();
    let tree = chain(&mut world, Some(zone(1)), 3);
    let gone = chain(&mut world, Some(zone(2)), 1)[0];
    assert!(world.despawn(gone));
    assert!(!world.set_parent(tree[0], Some(tree[2])), "it would loop");
    assert!(!world.set_parent(tree[1], Some(gone)), "it is not alive");
    assert_all_of(&world, &tree, Some(zone(1)), "refused");
}

#[test]
fn a_thing_dropped_by_the_game_stays_in_the_active_zone() {
    let (mut world, _) = empty_world();
    let player = chain(&mut world, None, 1)[0];
    let guard = chain(&mut world, Some(zone(1)), 1)[0];
    let carry = |world: &mut World, carrier: EntityId| {
        let bag = chain(world, None, 3);
        assert!(world.set_parent(bag[0], Some(carrier)));
        bag
    };

    let [early, dropped, taken] = [player, player, guard].map(|by| carry(&mut world, by));
    assert!(world.set_parent(early[0], None));
    assert_all_of(&world, &early, None, "dropped with no zone active");

    world.set_active_zone(Some(zone(2)));
    assert!(world.set_parent(dropped[0], None));
    assert_all_of(&world, &dropped, Some(zone(2)), "dropped by the game");
    assert!(world.set_parent(taken[0], None));
    assert_all_of(&world, &taken, Some(zone(1)), "dropped by the guard");

    assert!(world.set_parent(player, None));
    assert_all_of(&world, &[player], None, "no one let it go");
    assert_zones_agree(&world, "all dropped");
}

#[test]
fn moving_a_child_alone_is_refused() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let gone = world.spawn(Position(7));
        assert!(world.despawn(gone));
        let before = Seen::of(&world);
        // Its parent is of zone 1.
        let child = first[1];
        assert!(!world.move_to_zone(child, Some(zone(2))));
        assert!(!world.move_to_zone(child, None));
        assert!(!world.move_to_zone(gone, Some(zone(2))), "it is dead");
        assert_eq!(Seen::of(&world), before, "a refused move changes nothing");

        assert!(
            world.move_to_zone(child, Some(zone(1))),
            "it is there already"
        );
        assert_eq!(Seen::of(&world), before, "a move to where it is");
    }
}

#[test]
fn an_entity_moved_takes_all_beneath_it() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let tree = [0, 1, 2, 3, 12].map(|n| first[n]);
        let rest: Vec<EntityId> = (first.iter().copied())
            .filter(|entity| !tree.contains(entity))
            .collect();
        for to in [Some(zone(2)), None, Some(zone(3)), Some(zone(1))] {
            let context = format!("{rows} rows, to {to:?}");
            let mut expected = Seen::of(&world);
            for entity in tree {
                let being = expected.beings.get_mut(&number(entity));
                being.expect("alive").1 = to;
            }
            assert!(world.move_to_zone(tree[0], to), "{context}");
            assert_eq!(Seen::of(&world), expected, "{context}");
            assert_all_of(&world, &rest, Some(zone(1)), &context);
            assert_zones_agree(&world, &context);
            assert_pages_keep_their_zones(&world, &context);
        }
    }
}

/// An entity whose parent died alone has no one to go with.
#[test]
fn an_entity_whose_parent_is_gone_moves_on_its_own() {
    let (mut world, _) = empty_world();
    let tree = chain(&mut world, Some(zone(1)), 3);
    assert!(world.despawn(tree[0]));
    assert_all_of(
        &world,
        &tree[1..],
        Some(zone(1)),
        "they stay where they were",
    );
    assert!(world.move_to_zone(tree[1], Some(zone(2))));
    assert_all_of(&world, &tree[1..], Some(zone(2)), "moved");
}
