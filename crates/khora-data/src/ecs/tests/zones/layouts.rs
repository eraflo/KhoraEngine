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

//! How large a group is before it has a page changes where rows are, and nothing else.

use super::detached_worlds::recorded;
use super::random_play::{Out, Player};
use super::*;
use crate::ecs::{Changed, Tick};
use crate::scene::capture_world;
use crate::tests::rng::Rng;

/// How many plays are tried, and how many turns each lasts.
const PLAYS: u64 = 4;
const TURNS: i32 = 60;

/// The layouts compared: a page a group, a page for the large ones, none.
const COMPARED: [usize; 3] = [1, 64, usize::MAX];

/// Who an observer of `Position` or of `Note` that last ran at `since` is told of.
fn told(world: &World, cast: &Cast, since: Tick) -> [Vec<(u32, u32)>; 2] {
    let places = world.query::<(EntityId, Changed<Position>)>().since(since);
    let places = places.map(|(entity, ())| number(entity)).collect();
    let notes = world.holders_changed_since(cast.note, since);
    let notes = notes.into_iter().map(number).collect();
    [places, notes].map(|mut told: Vec<(u32, u32)>| {
        told.sort_unstable();
        told
    })
}

/// A [`town`] where zone 1 holds a crowd besides: more than 64 rows of one signature.
fn city(rows: usize) -> (World, Cast) {
    let Town {
        mut world, cast, ..
    } = town(rows);
    world.set_active_zone(Some(zone(1)));
    for n in 0..70 {
        world.spawn((Position(n), Velocity(n), RenderId(n)));
    }
    maintain(&mut world, 1);
    (world, cast)
}

#[test]
fn the_layout_changes_nothing_the_game_sees() {
    for seed in 1..=PLAYS {
        let mut worlds = COMPARED.map(|rows| {
            let (world, cast) = city(rows);
            let player = Player::new(Rng::new(seed));
            (world, cast, player, Tick(0))
        });
        for turn in 0..TURNS {
            let context = format!("play {seed}, turn {turn}");
            let seen = worlds.each_mut().map(|(world, cast, player, since)| {
                let last = *since;
                *since = world.begin_run();
                world.end_run();
                player.turn(world, cast, turn);
                let told = told(world, cast, last);
                let whole = (turn % 6 == 0).then(|| {
                    let captured = capture_world(world).expect("captured");
                    (Seen::of(world), recorded(&captured))
                });
                let out: Vec<_> = player.out.iter().map(Out::entities).collect();
                (told, whole, out, world.zones().collect::<Vec<_>>())
            });
            let [first, second, third] = seen;
            assert_eq!(first, second, "{context}: 1 row against 64");
            assert_eq!(first, third, "{context}: 1 row against none");
        }
    }
}
