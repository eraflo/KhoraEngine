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

//! Games played at random with a mod, then without it, then with it again: each is the game played
//! with the mod all along.
//!
//! The same turns are played in both. Without the mod, none touches what is missing or dormant,
//! but through its bearer, which may be hung elsewhere, moved or destroyed.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_data::ecs::{Dormant, Imprint, Light, Member, Traveller, World};
use khora_io::zones::ZoneStage;

use super::super::authors::{beneath, live, reloaded};
use super::super::references::aim_at;
use super::super::rig::{placed, stand, zone_of_level, Journey};
use super::super::saved::{save, HOUSE};
use super::{
    assert_same, author_with_a, give, identify, ids, reopen, start, try_load_without, with_the_mod,
    without_the_mod, LANTERN, RACK, SWORD, TOWN, WOOD,
};
use crate::stamped_project::asset;

/// How many games are played, each of its own seed.
const GAMES: u64 = 40;

/// How many turns are played with the mod, then without it.
const TURNS: [usize; 2] = [16, 12];

/// One thing done in a game, to those of these identities.
#[derive(Debug, Clone, Copy)]
enum Turn {
    Walk(PersistentId, f32),
    /// Lit if it was not, put out if it was.
    Light(PersistentId),
    Hang(PersistentId, Option<PersistentId>),
    Carry(PersistentId, Option<ZoneId>),
    Make(PersistentId, Option<ZoneId>),
    /// The stamp of that path laid in the hands of the second, its root known as the first.
    Give(&'static str, PersistentId, PersistentId),
    Destroy(PersistentId),
    /// The first aims at the second, if it aims at no one.
    Aim(PersistentId, PersistentId),
    /// Opened if it is not, left if it is.
    Travel(&'static str),
}

/// Plays `turn` in `game`.
fn play(game: &mut Journey, turn: Turn) {
    match turn {
        Turn::Walk(one, x) => {
            let one = live(game, one);
            assert!(game.world().set_component(one, placed(x)));
        }
        Turn::Light(one) => {
            let one = live(game, one);
            let world = game.world();
            if world.remove_component::<Light>(one).is_err() {
                world.add_component(one, Light::point()).expect("unlit");
            }
        }
        Turn::Hang(one, parent) => {
            let [one, parent] = [Some(one), parent].map(|id| id.map(|id| live(game, id)));
            game.world().set_parent(one.expect("given"), parent);
        }
        Turn::Carry(one, zone) => {
            let one = live(game, one);
            assert!(game.world().set_parent(one, None));
            assert!(game.world().move_to_zone(one, zone));
        }
        Turn::Make(id, zone) => {
            let world = game.world();
            let active = world.active_zone();
            world.set_active_zone(zone);
            let made = stand(world, &format!("Made {}", id.to_bits() % 1_000), 1.5);
            world.set_active_zone(active);
            world.set_persistent_id(made, id);
        }
        Turn::Give(stamp, id, bearer) => {
            let bearer = live(game, bearer);
            let root = give(game, stamp, bearer);
            identify(game.world(), root, id);
        }
        Turn::Destroy(one) => {
            let one = live(game, one);
            game.world().despawn_subtree(one);
        }
        Turn::Aim(one, whom) => {
            let [one, whom] = [one, whom].map(|id| live(game, id));
            let world = game.world();
            let aim = world.components().key_named("Aim");
            if aim.is_none_or(|key| world.row(one, key).is_none()) {
                aim_at(world, one, whom);
            }
        }
        Turn::Travel(path) => {
            let stage = game.stage(zone_of_level(path));
            if stage == Some(ZoneStage::Open) {
                game.leave(path);
            } else {
                game.arrive(path);
            }
        }
    }
}

/// Returns `one` and all beneath it.
fn with_all_beneath(game: &Journey, one: EntityId) -> Vec<EntityId> {
    let mut all = vec![one];
    let mut next = 0;
    while let Some(one) = all.get(next) {
        all.extend(beneath(game, *one));
        next += 1;
    }
    all
}

/// Returns whether `one` is the root of an imprint of a level.
fn is_of_a_level(world: &World, one: EntityId) -> bool {
    let id = world.persistent_id(one).expect("alive");
    world.get::<Imprint>(one).is_some() && world.get::<Member>(one).is_none() && !id.is_created()
}

/// Returns whether a traveller in the zone of `path` bears what that level holds of the mod: let
/// off as the zone is left, it would take along what is not told without its stamp.
fn takes_a_lamp_away(game: &Journey, path: &str) -> bool {
    let world = &game.engine.world;
    let held = asset(if path == WOOD { LANTERN } else { RACK });
    let is_it = |one: &EntityId| {
        let stamp = world.get::<Imprint>(*one).map(|imprint| imprint.stamp);
        stamp == Some(held) && is_of_a_level(world, *one)
    };
    let zone = Some(zone_of_level(path));
    let mut travellers = world
        .iter_entities()
        .filter(|one| world.zone_of(*one) == zone && world.get::<Traveller>(*one).is_some());
    travellers.any(|one| with_all_beneath(game, one).iter().any(is_it))
}

/// Draws the turns of one game.
struct Dice {
    state: u64,
    made: u64,
}

impl Dice {
    fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            made: seed * 1_000,
        }
    }

    /// Returns a number in `0..n`, the same each run.
    fn below(&mut self, n: usize) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state % n as u64) as usize
    }

    /// Returns an identity no one has, the same each run.
    fn identity(&mut self) -> PersistentId {
        self.made += 1;
        PersistentId::seeded(7, self.made)
    }

    /// Returns one of those of `game` that a turn may touch: no part of an imprint, and none that
    /// is missing or dormant in `there`, where the mod is gone.
    fn one(&mut self, game: &Journey, there: Option<&Journey>) -> EntityId {
        let world = &game.engine.world;
        let is_awake = |id: PersistentId| {
            there.is_none_or(|there| {
                let one = there.engine.live(id);
                one.is_some_and(|one| there.engine.world.get::<Dormant>(one).is_none())
            })
        };
        let mut all: Vec<_> = world
            .iter_entities()
            .filter(|one| world.get::<Member>(*one).is_none())
            .map(|one| (world.persistent_id(one).expect("alive"), one))
            .filter(|(id, _)| is_awake(*id))
            .collect();
        all.sort_unstable_by_key(|(id, _)| *id);
        all[self.below(all.len())].1
    }

    /// Returns the game itself, or a place open in `game`.
    fn place(&mut self, game: &Journey) -> Option<ZoneId> {
        let open = game.states().into_iter();
        let open = open.filter(|state| state.stage == ZoneStage::Open);
        let places: Vec<_> = open.map(|state| Some(state.zone)).chain([None]).collect();
        places[self.below(places.len())]
    }

    /// Draws a turn to play in `game`, and in `there` where the mod is gone; `None` for one that
    /// may not be played.
    fn turn(&mut self, game: &Journey, there: Option<&Journey>) -> Option<Turn> {
        let world = &game.engine.world;
        let id = |one| world.persistent_id(one).expect("alive");
        let [one, other] = [0; 2].map(|_| self.one(game, there));
        let all = with_all_beneath(game, one);
        let changes_place = |zone| there.is_none() || zone == world.zone_of(one);
        // A lamp of a level is not told without its stamp, nor whom it goes with.
        let may_go_to = |zone| changes_place(zone) || !all.iter().any(|o| is_of_a_level(world, *o));
        let x = self.below(100) as f32;
        match self.below(20) {
            0..=2 => Some(Turn::Walk(id(one), x)),
            3 | 4 => Some(Turn::Light(id(one))),
            5..=7 => {
                let mut above = std::iter::successors(Some(other), |one| {
                    world.get::<khora_data::ecs::Parent>(*one).map(|up| up.0)
                });
                // One of a level never hangs from what the mod brought.
                let is_modded = above.any(|one| world.get::<Imprint>(one).is_some());
                let mut plain = all.iter().filter(|o| world.get::<Member>(**o).is_none());
                let is_made = plain.all(|one| id(*one).is_created());
                let may_hang = (is_made || !is_modded) && may_go_to(world.zone_of(other));
                may_hang.then(|| Turn::Hang(id(one), Some(id(other))))
            }
            8 | 9 => {
                let zone = self.place(game);
                may_go_to(zone).then(|| Turn::Carry(id(one), zone))
            }
            10 | 11 => {
                let made = self.identity();
                Some(Turn::Make(made, self.place(game)))
            }
            12 | 13 if there.is_none() => {
                let stamp = [SWORD, RACK, LANTERN][self.below(3)];
                Some(Turn::Give(stamp, self.identity(), id(one)))
            }
            14 => {
                // What hangs from a lamp of a level is not told to hang there, without its stamp.
                let lamps = all.iter().filter(|one| is_of_a_level(world, **one));
                let mut on_lamps = lamps.flat_map(|lamp| with_all_beneath(game, *lamp));
                let bears =
                    on_lamps.any(|o| !is_of_a_level(world, o) && world.get::<Member>(o).is_none());
                (there.is_none() || !bears).then(|| Turn::Destroy(id(one)))
            }
            15 | 16 => {
                let is_told = !is_of_a_level(world, other);
                is_told.then(|| Turn::Aim(id(one), id(other)))
            }
            17..=19 => {
                let path = [WOOD, TOWN][self.below(2)];
                let may_travel = there.is_none() || !takes_a_lamp_away(game, path);
                may_travel.then_some(Turn::Travel(path))
            }
            _ => None,
        }
    }
}

/// **A game played without a mod for a while is the one played with it all along**, once the mod
/// is back: everyone, where they are, what they hold, whom they name and the places.
#[test]
fn random_games_without_a_mod() {
    for seed in 1..=GAMES {
        let mut dice = Dice::new(seed);
        let journey = with_the_mod();
        author_with_a(&journey, TOWN, RACK);
        let mut journey = start(journey, HOUSE);
        for name in ["Player", "Bag", "Crate"] {
            let one = journey.the(name);
            journey.world().set_persistent_id(one, dice.identity());
        }
        let mut done = Vec::new();
        for _ in 0..TURNS[0] {
            if let Some(turn) = dice.turn(&journey, None) {
                done.push(format!("{turn:?}"));
                play(&mut journey, turn);
            }
        }
        let file = save(&mut journey, Some(HOUSE));

        let mut there = without_the_mod(&journey);
        let accepted = ids(&[LANTERN, SWORD]);
        let read = try_load_without(&mut there, &file, HOUSE, &accepted);
        read.unwrap_or_else(|error| panic!("{error}: seed {seed}\n{}", done.join("\n")));
        // One that was destroyed may be named still: that is told.
        let (mut all_along, _) = reloaded(&journey, &file, Some(HOUSE));
        done.push("the mod is gone".to_owned());
        for _ in 0..TURNS[1] {
            if let Some(turn) = dice.turn(&all_along, Some(&there)) {
                done.push(format!("{turn:?}"));
                play(&mut there, turn);
                play(&mut all_along, turn);
            }
        }
        let since = save(&mut there, Some(HOUSE));

        let (mut back, _) = reloaded(&journey, &since, Some(HOUSE));

        let context = format!("seed {seed}\n{}", done.join("\n"));
        reopen(&mut back);
        reopen(&mut all_along);
        assert_same(&mut back, &mut all_along, &context);
    }
}
