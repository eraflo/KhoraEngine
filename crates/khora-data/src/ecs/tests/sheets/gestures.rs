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
//! What laying, wiping and pressing a sheet answer, and the sheets a world says are laid.

use super::*;
use crate::ecs::Tick;

#[test]
fn a_world_wiped_is_as_its_sheet_was_laid() {
    let (mut world, cast) = crowd();
    let then = Held::of(&world);
    let sheet = world.lay_sheet();
    assert_put_back(&world, &then, "laying changes nothing");

    let made = stir(&mut world, &cast);
    assert_ne!(Held::of(&world), then, "the world went on");
    let wiped = wipe(&mut world, sheet);

    assert!(wiped.relaid.is_empty(), "no declaration was edited");
    assert_put_back(&world, &then, "wiped");
    for entity in made {
        assert!(!world.contains(entity), "{entity:?} was made since");
    }
}

/// Dying twice wipes one checkpoint twice.
#[test]
fn a_sheet_wiped_twice_goes_back_to_the_same_moment() {
    let (mut world, cast) = crowd();
    let then = Held::of(&world);
    let sheet = world.lay_sheet();
    for time in 0..3 {
        stir(&mut world, &cast);
        wipe(&mut world, sheet);
        assert_put_back(&world, &then, &format!("wiped {time} times before"));
        assert_eq!(Held::of(last_laid(&world).1), then, "its photo");
    }
    // With nothing played since.
    wipe(&mut world, sheet);
    assert_put_back(&world, &then, "wiped blank");
}

#[test]
fn a_world_with_no_sheet_laid_refuses_to_wipe_or_press() {
    let (mut world, _) = crowd();
    let then = Held::of(&world);
    let upkeep = Upkeep::of(&world);
    assert_eq!(world.laid_sheets().count(), 0);

    assert!(world.wipe_sheet().is_none());
    assert_eq!(world.press_sheet(), None);

    assert_put_back(&world, &then, "nothing laid");
    assert_eq!(Upkeep::of(&world), upkeep);
    assert_eq!(world.returned_at(), Tick(0));
}

#[test]
fn the_laid_sheets_are_told_from_the_oldest_each_with_its_moment() {
    let (mut world, cast) = crowd();
    let first = (world.lay_sheet(), Held::of(&world));
    stir(&mut world, &cast);
    let second = (world.lay_sheet(), Held::of(&world));
    world.spawn(Position(30));

    let laid: Vec<_> = (world.laid_sheets())
        .map(|(sheet, photo)| (sheet, Held::of(photo)))
        .collect();
    assert_eq!(laid, [first, second]);
}

/// Numbers are the process's: one world's sheet is never taken for another's.
#[test]
fn no_two_sheets_have_one_number() {
    let [mut one, mut other] = [crowd().0, crowd().0];
    let mut given = HashSet::new();
    for _ in 0..3 {
        for world in [&mut one, &mut other] {
            assert!(given.insert(world.lay_sheet()));
        }
    }
    let pressed = one.press_sheet().expect("laid");
    assert!(given.contains(&pressed));
    assert!(given.insert(one.lay_sheet()), "not the number just pressed");
}

/// A photo of the world would otherwise keep every photo below it.
#[test]
fn a_photo_holds_no_laid_sheet() {
    let (mut world, _) = crowd();
    world.lay_sheet();
    world.lay_sheet();
    for (sheet, photo) in world.laid_sheets() {
        assert_eq!(photo.laid_sheets().count(), 0, "the photo of {sheet:?}");
    }
    let photo = world.photo();
    assert_eq!(photo.laid_sheets().count(), 0);
    assert_eq!(world.laid_sheets().count(), 2);
}

/// Whoever ran before the wipe sees it, whoever runs after it does not see it again.
#[test]
fn a_world_tells_when_it_was_last_put_back() {
    let (mut world, cast) = crowd();
    assert_eq!(world.returned_at(), Tick(0));
    let sheet = world.lay_sheet();
    stir(&mut world, &cast);
    assert_eq!(world.returned_at(), Tick(0), "laid, not wiped");

    let mut seen = Tick(0);
    for _ in 0..2 {
        let last_run = world.begin_run();
        world.end_run();
        wipe(&mut world, sheet);
        let returned = world.returned_at();
        assert!(returned > last_run, "{returned:?} after {last_run:?}");
        assert!(returned > seen);
        seen = returned;

        let next_run = world.begin_run();
        assert!(world.returned_at() <= next_run, "never ahead of the clock");
        world.end_run();
        assert_eq!(world.returned_at(), returned, "by the wipe alone");
    }
    world.press_sheet().expect("laid");
    assert_eq!(world.returned_at(), seen, "pressing puts nothing back");
}
