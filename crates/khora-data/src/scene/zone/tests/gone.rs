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

//! Whom a game counts as away from their level, as its zones open and are left.

use super::*;
use crate::scene::{Away, GameZones};

/// A level holding two trees.
fn trees() -> SceneRecord {
    level(|world| {
        put(world, 1, "Tree 1", 1.0);
        put(world, 2, "Tree 2", 2.0);
    })
}

/// Returns a trip whose zone 1 was left once its first tree went to zone 2, and what it kept.
fn with_a_tree_gone() -> (Trip, PersistentId, ZoneSheet) {
    let mut trip = Trip::default();
    for one in [1, 2] {
        trip.open(zone(one), &trees(), None);
    }
    let tree = trip.at(zone(1), 1);
    assert!(trip.world.move_to_zone(tree, Some(zone(2))));
    let known = PersistentId::within(zone(1).as_id(), id(1));
    let sheet = trip.leave(zone(1), &trees());
    (trip, known, sheet)
}

/// Returns a game whose zone 1 is left, keeping `sheet`.
fn game_with(sheet: ZoneSheet) -> GameZones {
    GameZones {
        closed: BTreeMap::from([(zone(1), Arc::new(sheet))]),
        ..GameZones::default()
    }
}

fn ids(away: &[Arc<Away>]) -> Vec<PersistentId> {
    away.iter().flat_map(|away| &away.ids).copied().collect()
}

/// **One that left a zone before it was closed is away**: the zone says so once left, and the
/// game once the zone is open again.
#[test]
fn one_that_left_before_its_zone_was_closed_is_away() {
    let (_, tree, sheet) = with_a_tree_gone();
    let mut game = game_with(sheet);
    assert_eq!(ids(&game.away), []);

    let away = game.who_is_away();

    assert_eq!(ids(&away), [tree]);
    assert_eq!(away[0].home, Some(zone(1)));
    let sheet = game.note_landed(zone(1), &[]);
    assert!(sheet.is_some_and(|sheet| sheet.is_written()));
    assert!(game.closed.is_empty());
    assert_eq!(ids(&game.away), [tree]);
}

/// **What a landing brings replaces what was kept of the same ones**, each kept once.
#[test]
fn what_a_landing_brings_is_kept_once() {
    let (_, tree, sheet) = with_a_tree_gone();
    let mut game = game_with(sheet);
    let newer = Arc::new(Away {
        level: AssetUUID::new_v5("levels/newer.kscene"),
        ..Away::clone(&game.who_is_away()[0])
    });

    game.note_landed(zone(1), &[Arc::clone(&newer)]);

    assert_eq!(game.away, [newer]);
    assert_eq!(ids(&game.away), [tree]);
}

/// **One back in its zone is away no more** once that zone is left; one still out is.
#[test]
fn one_back_home_is_away_no_more() {
    let (mut trip, tree, sheet) = with_a_tree_gone();
    let away = game_with(sheet).who_is_away();
    let entity = trip.known(tree);

    assert_eq!(Away::but_home(&away, &trip.world, zone(1)), away);
    assert!(trip.world.move_to_zone(entity, Some(zone(1))));

    assert_eq!(Away::but_home(&away, &trip.world, zone(1)), []);
    assert_eq!(Away::but_home(&away, &trip.world, zone(2)), away);
}

/// **A zone left tells whom it draws**, and a directory told of them knows them though none
/// has an id: nothing else says a tree carried there still lives.
#[test]
fn those_a_zone_left_draws_are_known() {
    let (mut trip, tree, _) = with_a_tree_gone();
    let sheet = trip.leave(zone(2), &trees());
    sheet.write().expect("written");
    sheet.forget(&mut trip.world);
    let game = game_with(sheet);
    let directory = trip.world.directory();
    assert!(!directory.knows(tree), "its id is given back");

    let drawn = game.drawn();

    assert_eq!(drawn, [tree]);
    let directory = directory.also_knowing(drawn);
    assert!(directory.knows(tree));
    assert_eq!(directory.entity(tree), None);
    assert!(!directory.knows(id(77)));
}

/// **One back in a zone whose level lacks it is still away from it**: the zone, left again,
/// says so; one its level holds is of the level again.
#[test]
fn one_back_where_its_level_lacks_it_is_still_away() {
    for is_lacking in [false, true] {
        let (mut trip, tree, sheet) = with_a_tree_gone();
        let away = game_with(sheet).who_is_away();
        let entity = trip.known(tree);
        assert_eq!(Away::back_home(&away, &trip.world, zone(1)), []);
        assert!(trip.world.move_to_zone(entity, Some(zone(1))));
        let back = Away::back_home(&away, &trip.world, zone(1));
        assert_eq!(back, away);
        let opened = match is_lacking {
            false => trees(),
            true => level(|world| {
                put(world, 2, "Tree 2", 2.0);
            }),
        };

        let sheet = trip.leave(zone(1), &opened).with_back(back);

        assert_eq!(sheet.gone(), away, "all that are told, until it is written");
        let game = game_with(sheet);
        let still = ids(&game.who_is_away()).contains(&tree);
        assert_eq!(still, is_lacking);
    }
}

/// **A game tells what became of those of a zone left**, by the sheet of that zone alone: whom
/// it hung elsewhere or let go of, and whom it erased; nothing of a zone no one is away from.
#[test]
fn a_game_tells_the_fates_of_a_zone_left() {
    let grove = level(|world| {
        let trees = [1, 2, 3, 4, 5].map(|n| put(world, n, &format!("Tree {n}"), n as f32));
        assert!(world.set_parent(trees[3], Some(trees[4])));
    });
    let mut trip = Trip::default();
    trip.open(zone(1), &grove, None);
    let [hung, erased, still, let_go, _] = [1, 2, 3, 4, 5].map(|n| trip.at(zone(1), n));
    assert!(trip.world.set_parent(hung, Some(still)));
    assert!(trip.world.set_parent(let_go, None));
    assert!(trip.world.despawn(erased));
    let game = game_with(trip.leave(zone(1), &grove));
    let known = |n| PersistentId::within(zone(1).as_id(), id(n));
    let away = Arc::new(Away {
        home: Some(zone(1)),
        ids: [id(77)].into(),
        ..Away::clone(&game_with(with_a_tree_gone().2).who_is_away()[0])
    });

    let directory = game.tell(trip.world.directory(), &[away]);

    let fates = directory.fates(Some(zone(1))).expect("one is away from it");
    assert_eq!(fates.hung, [known(1), known(4)].into());
    assert_eq!(fates.erased, [known(2)].into());
    assert!(!fates.settle(known(3)));
    let untold = game.tell(trip.world.directory(), &[]);
    assert!(
        untold.fates(Some(zone(1))).is_none(),
        "its sheet is not read"
    );
}
