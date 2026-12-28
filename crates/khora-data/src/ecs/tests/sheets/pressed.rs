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
//! Pressing a sheet keeps what was played over it: the world is as if none had been laid.

use super::*;

/// How many plays are tried, and how many turns each lasts.
const PLAYS: u64 = 24;
const TURNS: i32 = 120;

#[test]
fn pressing_changes_nothing_of_the_world() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    stir(&mut world, &cast);
    let (played, upkeep) = (Held::of(&world), Upkeep::of(&world));

    assert_eq!(world.press_sheet(), Some(sheet));

    assert_put_back(&world, &played, "pressed");
    assert_eq!(Upkeep::of(&world), upkeep, "no observer has a thing to see");
    assert_eq!(world.laid_sheets().count(), 0);
    assert!(world.wipe_sheet().is_none(), "nothing to go back to");
    assert_put_back(&world, &played, "and nothing went back");
}

#[test]
fn an_index_freed_on_a_sheet_is_given_again_once_it_is_pressed() {
    let (mut world, cast) = crowd();
    world.lay_sheet();
    let gone = [1, 4, 6].map(|n| cast.entities[n]);
    for entity in gone {
        assert!(world.despawn(entity));
    }
    let slots = world.entities.slots();
    world.press_sheet().expect("laid");

    let made: HashSet<u32> = (0..3).map(|n| world.spawn(Position(n)).index).collect();
    assert_eq!(made, gone.map(|entity| entity.index).into());
    assert_eq!(world.entities.slots(), slots, "the store does not grow");
    for entity in gone {
        assert!(!world.contains(entity), "its generation moved on");
    }
}

#[test]
fn a_sheet_laid_and_pressed_at_once_leaves_no_trace() {
    let (mut world, mut twin) = (crowd().0, crowd().0);
    assert_eq!(Held::of(&world), Held::of(&twin));
    for _ in 0..3 {
        world.lay_sheet();
        world.press_sheet().expect("laid");
    }
    let made = [&mut world, &mut twin].map(|world| world.spawn(Position(9)));
    assert_eq!(made[0], made[1], "ids are given as ever");
    assert_eq!(Held::of(&world), Held::of(&twin));
    assert_eq!(Upkeep::of(&world), Upkeep::of(&twin));
}

/// Sheets come and go under a random play; the twin never has one.
#[test]
fn pressing_down_equals_having_played_without_the_sheet() {
    for seed in 1..=PLAYS {
        let ((world, cast), (twin, _)) = (crowd(), crowd());
        assert_eq!(Held::of(&world), Held::of(&twin));
        let mut alike = Alike::new(world, twin);
        let [mut ours, mut its] = [Rng::new(seed), Rng::new(seed)];
        let mut when = Rng::new(seed + PLAYS);

        for turn in 0..TURNS {
            let context = format!("play {seed}, turn {turn}");
            let laid = alike.world.laid_sheets().count();
            match when.below(12) {
                0 if laid < 3 => {
                    alike.world.lay_sheet();
                }
                1 if laid > 0 => {
                    alike.world.press_sheet().expect("laid");
                    alike.assert_same_values(&format!("{context}, pressed"));
                }
                _ => {}
            }
            alike.play(&cast, &mut ours, &mut its, turn);
            if turn % 8 == 0 {
                alike.assert_same_values(&context);
            }
        }

        while alike.world.press_sheet().is_some() {}
        let context = format!("play {seed}, over");
        alike.assert_same_values(&context);
        assert_every_index_serves(&mut alike.world, &context);
    }
}
