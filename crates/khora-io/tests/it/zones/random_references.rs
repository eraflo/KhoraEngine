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

//! Whom everyone names, over random turns of a game's frames: places opened and left, sheets
//! and searches late, checkpoints, companions, moves between places, a stamp among them.
//!
//! No model is kept: an entity's name says its own number, and that of the one it aims at.

use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_data::ecs::{Name, Traveller, World};
use khora_data::scene::lay_stamp;
use khora_data::scene::loading::LoadKind;
use khora_io::zones::ZoneStage;

use super::references::{aim_at, aimed_at};
use super::rig::{make_traveller, put, stand, zone_of_level, Journey};
use crate::checkpoints_over_scene_loads::scene_of;
use crate::stamped_project::{asset, TURRET};

pub(super) const PATHS: [&str; 3] = [
    "levels/wood.kscene",
    "levels/town.kscene",
    "levels/fort.kscene",
];

/// The number of the player each level brings.
const PLAYER: i64 = 9_000;

/// Enough made in a place left for the ids no one names to be searched.
const CROWD: usize = 4_300;

/// Returns the number of `entity`, and that of the one it aims at, 0 for no one.
fn numbers(world: &World, entity: EntityId) -> Option<(i64, i64)> {
    let (own, aimed) = world.get::<Name>(entity)?.as_str().split_once('|')?;
    Some((own.parse().ok()?, aimed.parse().ok()?))
}

/// Returns the name of the entity numbered `own`, that aims at no one.
fn numbered(own: i64) -> String {
    format!("{own}|0")
}

/// Makes `holder` aim at `whom`, whose number is `number`, whomever it aimed at.
fn aim(world: &mut World, holder: EntityId, whom: EntityId, number: i64) {
    if let Some(key) = world.components().key_named("Aim") {
        world.remove_component_by_key(holder, key);
    }
    aim_at(world, holder, whom);
    let (own, _) = numbers(world, holder).expect("numbered");
    assert!(world.set_component(holder, Name::new(format!("{own}|{number}"))));
}

/// Puts the player of every level in `world`.
fn put_player(world: &mut World) -> EntityId {
    let player = put(world, 9, &numbered(PLAYER), 0.0);
    make_traveller(world, player, "player");
    player
}

/// Writes the three levels: two of plain entities, one of a turret's imprint. Each has one that
/// aims at the player, and one at another of the level.
fn author(journey: &Journey) {
    for (path, base) in [(PATHS[0], 100), (PATHS[1], 200)] {
        journey.levels.author(path, |world| {
            let ones = [1, 2, 3, 4].map(|n| put(world, n, &numbered(base + n as i64), 0.0));
            let player = put_player(world);
            aim(world, ones[0], player, PLAYER);
            aim(world, ones[1], ones[2], base + 3);
            assert!(world.set_parent(ones[3], Some(ones[2])));
        });
    }
    let stamps = journey.stamps(TURRET);
    journey
        .levels
        .author_with(PATHS[2], stamps.clone(), |world| {
            let root = lay_stamp(world, asset(TURRET), &*stamps).expect("the turret is laid");
            let mut parts: Vec<EntityId> = world.iter_entities().collect();
            parts.sort_by_key(|part| (*part != root, part.index));
            for (part, own) in parts.iter().zip(301..) {
                assert!(world.set_component(*part, Name::new(numbered(own))));
            }
            let player = put_player(world);
            aim(world, parts[1], player, PLAYER);
            aim(world, parts[2], parts[1], 302);
        });
}

/// A game played at random, and what was done in it.
pub(super) struct Play {
    pub(super) journey: Journey,
    state: u64,
    made: i64,
    pub(super) done: Vec<String>,
}

impl Play {
    /// Returns a game of seed `seed`; one in five has a crowd in the first level.
    pub(super) fn new(seed: u64) -> Self {
        let mut journey = Journey::new();
        author(&journey);
        if seed.is_multiple_of(5) {
            journey.arrive(PATHS[0]);
            let wood = zone_of_level(PATHS[0]);
            journey.world().set_active_zone(Some(wood));
            for _ in 0..CROWD {
                journey.world().spawn(());
            }
            journey.world().set_active_zone(None);
        }
        Self {
            journey,
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            made: 0,
            done: Vec::new(),
        }
    }

    /// Returns a number in `0..n`, the same each run.
    pub(super) fn below(&mut self, n: usize) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state % n as u64) as usize
    }

    /// Returns the living that have a number, in the order of their ids.
    fn living(&self) -> Vec<EntityId> {
        let world = &self.journey.engine.world;
        let mut living: Vec<EntityId> = world.iter_entities().collect();
        living.retain(|one| numbers(world, *one).is_some());
        living.sort_by_key(|one| (one.index, one.generation));
        living
    }

    /// Returns two of the living, the same one twice maybe.
    fn two(&mut self) -> Option<[EntityId; 2]> {
        let living = self.living();
        let mut one = || living[self.below(living.len())];
        (!living.is_empty()).then(|| [one(), one()])
    }

    /// Returns the game, or a place open.
    fn place(&mut self) -> Option<ZoneId> {
        let states = self.journey.states().into_iter();
        let open = states.filter(|state| state.stage == ZoneStage::Open);
        let mut places = vec![None];
        places.extend(open.map(|state| Some(state.zone)));
        places[self.below(places.len())]
    }

    /// Does one thing to the places, the checkpoints or the loads.
    pub(super) fn travel(&mut self) {
        let path = PATHS[self.below(PATHS.len())];
        let zone = zone_of_level(path);
        let journey = &mut self.journey;
        let checkpoints = journey.engine.checkpoints();
        let did = match self.state % 14 {
            0..=3 => format!("open {path}: {}", journey.try_open(zone, path).is_ok()),
            4..=6 => format!("close {path}: {}", journey.close(zone)),
            7 => {
                let laid = checkpoints.lay(&mut journey.engine.world);
                format!("lay: {}", laid.is_ok())
            }
            8 | 9 => format!("back: {}", checkpoints.go_back(&mut journey.engine.world)),
            10 => format!("keep: {}", checkpoints.keep(&mut journey.engine.world)),
            11 => {
                journey.sheets_wait = !journey.sheets_wait;
                format!("sheets wait: {}", journey.sheets_wait)
            }
            12 => {
                journey.sweeps_wait = !journey.sweeps_wait;
                format!("searches wait: {}", journey.sweeps_wait)
            }
            _ => {
                let added = LoadKind::Add(scene_of("Added"));
                format!("add: {:?}", journey.engine.file(added))
            }
        };
        self.done.push(did);
    }

    /// Does one thing to the entities of the world.
    pub(super) fn act(&mut self) {
        let Some([one, other]) = self.two() else {
            return;
        };
        let place = self.place();
        let act = self.below(10);
        let named = self.done.len();
        let world = self.journey.world();
        let (own, aimed) = numbers(world, one).expect("numbered");
        let did = match act {
            0 | 1 => {
                let (number, _) = numbers(world, other).expect("numbered");
                aim(world, one, other, number);
                "aim at"
            }
            2 if aimed != 0 => {
                let whom = aimed_at(world, one);
                aim(world, other, whom, aimed);
                "give its aim to"
            }
            3 | 4 => {
                self.made += 1;
                world.set_active_zone(place);
                stand(world, &numbered(-self.made), 0.0);
                world.set_active_zone(None);
                "make another beside"
            }
            5 => {
                world.despawn_subtree(one);
                "destroy, not"
            }
            6 => {
                world.move_to_zone(one, place);
                "move, not"
            }
            7 if one != other => {
                world.set_parent(one, Some(other));
                "hang under"
            }
            8 | 9 => {
                // By its own identity, by a name, by another since, or no more.
                let is_one = world.get::<Traveller>(one).is_some();
                match (is_one, act) {
                    (true, 8) => {
                        let left = world.remove_component::<Traveller>(one);
                        left.expect("it was one");
                        "travels no more, not"
                    }
                    (is_one, _) => {
                        let name = match own % 2 {
                            0 if !is_one => String::new(),
                            _ => format!("mate {own} of {named}"),
                        };
                        assert!(!is_one || world.remove_component::<Traveller>(one).is_ok());
                        make_traveller(world, one, &name);
                        "travels under a new name, not"
                    }
                }
            }
            _ => return,
        };
        self.done
            .push(format!("{one:?} {did} {other:?}, {place:?}"));
    }

    /// Fails unless everyone aims at whom it did: there if they are, asleep or dead if not.
    #[track_caller]
    pub(super) fn check(&self, seed: u64) {
        let world = &self.journey.engine.world;
        let context = || format!("seed {seed}\n{}", self.done.join("\n"));
        let mut by_number = HashMap::new();
        for one in self.living() {
            let (own, _) = numbers(world, one).expect("numbered");
            let twin = by_number.insert(own, one);
            assert_eq!(twin, None, "{own} is there twice: {}", context());
        }
        for (own, one) in &by_number {
            let (_, number) = numbers(world, *one).expect("numbered");
            if number == 0 {
                continue;
            }
            let whom = aimed_at(world, *one);
            let alive = world.contains(whom).then_some(whom);
            let expected = by_number.get(&number).copied();
            assert_eq!(alive, expected, "{own} aims at {number}: {}", context());
        }
    }
}

/// **Whom everyone names is whom they named**, through a game's frames: the one it was once back,
/// never another, and no one is there twice. With every place back, no one sleeps.
#[test]
fn everyone_names_whom_they_named_over_random_turns() {
    let mut searches = 0;
    for seed in 1..=30 {
        let mut play = Play::new(seed);
        for _ in 0..70 {
            if play.below(3) < 2 {
                play.travel();
            } else {
                play.act();
            }
            for _ in 0..[0, 0, 1, 1, 2, 4][play.below(6)] {
                play.journey.frame();
            }
            // Ids given back serve again.
            play.journey.world().spawn(());
            play.check(seed);
        }
        (play.journey.sheets_wait, play.journey.sweeps_wait) = (false, false);
        play.journey.settle();
        for path in PATHS {
            // One there already is refused.
            let _ = play.journey.try_open(zone_of_level(path), path);
            play.journey.settle();
            play.check(seed);
        }
        assert_eq!(play.journey.world().asleep_count(), 0, "seed {seed}");
        searches += play.journey.sweeps_run;
    }
    assert!(searches > 0, "the ids no one names are searched");
}
