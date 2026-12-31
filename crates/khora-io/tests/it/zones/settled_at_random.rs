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

//! Games played at random over levels and stamps nobody edits: a body asleep is never found awake,
//! whatever was opened, left, moved, saved and loaded meanwhile.

use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_data::ecs::{BodyMotion, BodyOrigin, RigidBody, World};
use khora_io::zones::ZoneStage;

use super::authors::arrive_told;
use super::random_references::{Play, PATHS};
use super::rig::zone_of_level;
use super::saved::{another, save, try_load};

/// How many games are played, each of its own seed.
const GAMES: u64 = 24;

/// How many turns a game lasts.
const TURNS: usize = 40;

/// Has everyone in `world` be a body asleep, one whose motion a save keeps.
fn lull(world: &mut World) {
    let everyone: Vec<EntityId> = world.iter_entities().collect();
    for one in everyone {
        if world.get::<RigidBody>(one).is_none() {
            let body = RigidBody {
                origin: BodyOrigin::Read,
                initial_velocity: Vec3::X,
                ..RigidBody::default()
            };
            world.add_component(one, body).expect("it had none");
        }
        if world.get::<BodyMotion>(one).is_none() {
            let motion = BodyMotion {
                asleep: true,
                ..BodyMotion::default()
            };
            world.add_component(one, motion).expect("it had none");
        }
    }
}

/// Returns how many bodies of `world` are asleep; fails if one is awake.
#[track_caller]
fn asleep(world: &World, context: &str) -> usize {
    let motions: Vec<bool> = world.query::<&BodyMotion>().map(|one| one.asleep).collect();
    let awake = motions.iter().filter(|asleep| !**asleep).count();
    assert_eq!(awake, 0, "awake, of {}: {context}", motions.len());
    motions.len()
}

/// **Nothing changed wakes no one**: over levels and stamps nobody edits, a body asleep is asleep
/// each time its place opens again, and in each run the game is loaded in.
#[test]
fn a_random_game_never_wakes_a_body() {
    let mut found = 0;
    for seed in (1..=GAMES).filter(|seed| !seed.is_multiple_of(5)) {
        let mut play = Play::new(seed);
        for _ in 0..TURNS {
            match play.below(12) {
                0..=5 => play.travel(),
                6..=10 => play.act(),
                _ => {
                    let waits = (play.journey.sheets_wait, play.journey.sweeps_wait);
                    play.journey.settle();
                    (play.journey.sheets_wait, play.journey.sweeps_wait) = waits;
                    lull(play.journey.world());
                    let file = save(&mut play.journey, None);
                    let mut there = another(&play.journey);
                    let read = try_load(&mut there, &file, None);
                    read.unwrap_or_else(|error| panic!("seed {seed}: {error}"));
                    std::mem::swap(&mut there.project, &mut play.journey.project);
                    play.journey = there;
                    play.done.push("in another run".to_owned());
                    let context = format!("seed {seed}\n{}", play.done.join("\n"));
                    found += asleep(play.journey.world(), &context);
                }
            }
            lull(play.journey.world());
            for _ in 0..play.below(4) {
                play.journey.frame();
                let context = format!("seed {seed}\n{}", play.done.join("\n"));
                asleep(play.journey.world(), &context);
                lull(play.journey.world());
            }
        }
        (play.journey.sheets_wait, play.journey.sweeps_wait) = (false, false);
        play.journey.settle();
        for path in PATHS {
            if play.journey.stage(zone_of_level(path)) != Some(ZoneStage::Open) {
                arrive_told(&mut play.journey, path);
            }
            let context = format!("seed {seed}\n{}\n{path}", play.done.join("\n"));
            found += asleep(play.journey.world(), &context);
        }
    }
    assert!(found > 1_000, "{found} bodies looked at");
}
