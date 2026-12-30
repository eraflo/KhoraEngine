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

//! Games played at random, saved and loaded: each is the one that was saved.

use super::random_references::{Play, PATHS};
use super::rig::zone_of_level;
use super::saved::{another, assert_same_game, save, standing, try_load};

/// How many games are played, each of its own seed.
const GAMES: u64 = 16;

/// How many turns a game lasts.
const TURNS: usize = 45;

/// Ends the turns the game of `play` began: what is asked for lands, and nothing waits.
fn settle(play: &mut Play) {
    let waits = (play.journey.sheets_wait, play.journey.sweeps_wait);
    play.journey.settle();
    // Those left stay held whole while the sheets wait: a save writes them itself.
    (play.journey.sheets_wait, play.journey.sweeps_wait) = waits;
}

/// Saves the game of `play`, loads it in another run, and goes on there.
#[track_caller]
fn go_on_in_another_run(play: &mut Play, seed: u64) {
    settle(play);
    let file = save(&mut play.journey, None);
    let mut there = another(&play.journey);
    let context = format!("seed {seed}\n{}", play.done.join("\n"));
    let read = try_load(&mut there, &file, None);
    read.unwrap_or_else(|error| panic!("{error}: {context}"));

    assert_same_game(&mut there, &mut play.journey, &context);

    // The project's files stay with the run that has them on disk.
    std::mem::swap(&mut there.project, &mut play.journey.project);
    play.journey = there;
    play.done.push("in another run".to_owned());
}

/// Saves the game of `play`, plays on, and loads it back in the same world.
#[track_caller]
fn come_back_to_the_save(play: &mut Play, seed: u64) {
    settle(play);
    let (everyone, zones, active, _) = standing(&mut play.journey);
    let file = save(&mut play.journey, None);
    for _ in 0..6 {
        play.act();
        play.travel();
        play.journey.frame();
    }
    settle(play);
    let context = format!("seed {seed}\n{}", play.done.join("\n"));
    let read = try_load(&mut play.journey, &file, None);
    read.unwrap_or_else(|error| panic!("{error}: {context}"));

    let (seen, there, on, _) = standing(&mut play.journey);
    assert_eq!(seen, everyone, "everyone: {context}");
    assert_eq!((there, on), (zones, active), "the zones: {context}");
    play.done.push("back to the save".to_owned());
}

/// **A game played at random is found again as it was saved**: everyone, whom they name, and the
/// zones, whatever was opened, left, made, destroyed, moved or gone back over before.
#[test]
fn random_games_are_found_again() {
    for seed in 1..=GAMES {
        let mut play = Play::new(seed);
        for turn in 0..TURNS {
            match play.below(12) {
                0..=4 => play.travel(),
                5..=9 => play.act(),
                10 => go_on_in_another_run(&mut play, seed),
                _ => come_back_to_the_save(&mut play, seed),
            }
            for _ in 0..play.below(3) {
                play.journey.frame();
            }
            if turn == TURNS - 1 {
                go_on_in_another_run(&mut play, seed);
            }
            play.check(seed);
        }
        (play.journey.sheets_wait, play.journey.sweeps_wait) = (false, false);
        for path in PATHS {
            // One there already is refused.
            let _ = play.journey.try_open(zone_of_level(path), path);
            play.journey.settle();
            play.check(seed);
        }
        assert_eq!(play.journey.world().asleep_count(), 0, "seed {seed}");
    }
}
