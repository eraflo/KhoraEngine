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

//! A level whose own values name the player it holds: the game has one already, or not.

use super::*;
use crate::scene::record::ReportKind;

/// What the level's player is known by, wherever it was met.
fn the_player() -> PersistentId {
    PersistentId::named("traveller:player")
}

/// A level whose guard, 1, aims at its player, 2, beside a lantern, 3.
fn guarded() -> SceneRecord {
    edited(&doors(3), |world| {
        let [guard, player] = [1, 2].map(|n| at(world, n));
        make_traveller(world, player, "player");
        let lock = ZoneLock { key: Some(player) };
        assert!(world.set_component(guard, lock));
    })
}

/// A game that has met its player: brought by another level, or made in play.
fn with_a_player(made_in_play: bool) -> (Trip, EntityId) {
    let mut trip = Trip::default();
    let player = if made_in_play {
        let player = trip.make("Own");
        make_traveller(&mut trip.world, player, "player");
        player
    } else {
        trip.open(zone(9), &guarded(), None);
        trip.known(the_player())
    };
    trip.had.insert(the_player());
    (trip, player)
}

/// **A level's guard aims at the game's player**, whoever that is: the level's own, one met in
/// another level, or one made in play. It does as well each time the zone comes back.
#[test]
fn a_levels_reference_to_its_player_binds() {
    for made_in_play in [false, true] {
        let context = format!("made in play: {made_in_play}");
        let (mut trip, player) = with_a_player(made_in_play);

        let said = trip.open(zone(1), &guarded(), None);

        assert_eq!(said, [], "{context}");
        let guard = trip.at(zone(1), 1);
        assert_eq!(trip.named_by(guard), Some(player), "{context}");
        for round in 0..2 {
            let sheet = trip.leave(zone(1), &guarded());
            let said = trip.open(zone(1), &guarded(), Some(&sheet));
            assert_eq!(said, [], "{context}, round {round}");
            assert_eq!(trip.at(zone(1), 1), guard, "{context}");
            assert_eq!(trip.named_by(guard), Some(player), "{context}");
        }
    }
}

/// **The player a level brings is aimed at from the start**, and once the zone comes back.
#[test]
fn a_guard_aims_at_the_player_its_level_brought() {
    let mut trip = Trip::default();
    assert_eq!(trip.open(zone(1), &guarded(), None), []);
    let (guard, player) = (trip.at(zone(1), 1), trip.known(the_player()));
    assert_eq!(trip.named_by(guard), Some(player));
    trip.had.insert(the_player());
    assert_eq!(trip.world.zone_of(player), None, "it is of the game");
    let sheet = trip.leave(zone(1), &guarded());

    assert_eq!(trip.open(zone(1), &guarded(), Some(&sheet)), []);

    assert_eq!(trip.named_by(guard), Some(player));
}

/// **Aiming at the game's player is nothing the player did**: when the author has the guard
/// aim elsewhere, it does.
#[test]
fn a_levels_reference_to_its_player_is_no_difference() {
    for made_in_play in [false, true] {
        let (mut trip, player) = with_a_player(made_in_play);
        assert_eq!(trip.open(zone(1), &guarded(), None), []);
        assert_eq!(trip.named_by(trip.at(zone(1), 1)), Some(player));
        let sheet = trip.leave(zone(1), &guarded());
        let newer = edited(&guarded(), |world| {
            let [guard, lantern] = [1, 3].map(|n| at(world, n));
            let lock = ZoneLock { key: Some(lantern) };
            assert!(world.set_component(guard, lock));
        });

        let said = trip.open(zone(1), &newer, Some(&sheet));

        assert_eq!(said, [], "made in play: {made_in_play}");
        let [guard, lantern] = [1, 3].map(|n| trip.at(zone(1), n));
        assert_eq!(trip.named_by(guard), Some(lantern));
    }
}

/// **A player dead since aims no one's gun**: the level that named it says so.
#[test]
fn a_levels_reference_to_a_dead_player_is_told() {
    let (mut trip, player) = with_a_player(true);
    assert!(trip.world.despawn(player));

    let said = trip.open(zone(1), &guarded(), None);

    assert_says_dead(&said, known_in(zone(1), 1));
    trip.assert_names_no_one(trip.at(zone(1), 1), "dead");
    assert!(said
        .iter()
        .all(|entry| entry.kind == ReportKind::DeadReference));
}
