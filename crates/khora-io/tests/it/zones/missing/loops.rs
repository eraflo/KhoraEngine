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

//! Stamps that hold themselves, or one another: what cannot be laid is gone without as what is not
//! there, and is back once they are mended.

use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;
use khora_data::ecs::World;
use khora_data::scene::{capture_subtree, collapse, lay_stamp, SceneRecord};

use super::super::authors::reloaded;
use super::super::rig::{put, Journey, Stamps};
use super::super::saved::{save, HOUSE};
use super::{
    assert_dormant, assert_same, author_with_a, dormant_in, give, ids, known, missing, mod_stamp,
    start, try_load_without, with_the_mod, without_the_mod, RACK, SWORD,
};
use crate::stamped_project::{asset, stamp_bytes, Engine};

/// Returns a stamp that holds the stamp at `path`, whatever that one holds.
fn holding(path: &str) -> SceneRecord {
    let stamps = Stamps(HashMap::from([(asset(path), mod_stamp("Held"))]));
    let mut world = World::new();
    let root = put(&mut world, 1, "Root", 0.0);
    let held = lay_stamp(&mut world, asset(path), &stamps).expect("it is laid");
    assert!(world.set_parent(held, Some(root)));
    let record = capture_subtree(&world, root).expect("it captures");
    collapse(&record, &stamps).expect("it links to the stamp")
}

/// Returns another run of the game of `whole`, its sword holding the stamp at `held`.
fn with_a_sword_holding(whole: &Journey, held: &str) -> Journey {
    let mut there = without_the_mod(whole);
    there.project.write(SWORD, &stamp_bytes(&holding(held)));
    there.engine = Engine::over(&there.project);
    there
}

/// Returns a game in its house, the stamp at `path` changed in the hands of its crate; and the
/// identity of that imprint.
fn with_a_crate_holding(path: &str) -> (Journey, PersistentId) {
    let mut journey = start(with_the_mod(), HOUSE);
    let crate_ = journey.the("Crate");
    let given = give(&mut journey, path, crate_);
    journey.walk(given, 5.0);
    let given = known(&journey, given);
    (journey, given)
}

/// Fails unless `whole`, saved, is refused in `looped` for lack of `lacks`, loads there without
/// them, and saved there is whole again with its own stamps; returns the game loaded without.
#[track_caller]
fn assert_gone_without(
    whole: &mut Journey,
    mut looped: Journey,
    lacks: &[AssetUUID],
    context: &str,
) -> Journey {
    let file = save(whole, Some(HOUSE));
    assert_eq!(missing(&mut looped, &file, HOUSE, &[]), lacks, "{context}");

    let read = try_load_without(&mut looped, &file, HOUSE, lacks);

    read.unwrap_or_else(|error| panic!("{context}: it loads without {lacks:?}: {error}"));
    let since = save(&mut looped, Some(HOUSE));
    let (mut mended, report) = reloaded(whole, &since, Some(HOUSE));
    assert_eq!(report.entries, [], "{context}");
    assert_same(&mut mended, whole, context);
    looped
}

/// **A stamp that holds itself, or two that hold each other, are gone without**: named, then the
/// imprint sleeps, and the save made so gives it back once they are mended.
#[test]
fn an_imprint_of_stamps_in_a_loop_sleeps_until_they_are_mended() {
    for (given, held, lacks) in [
        (SWORD, SWORD, ids(&[SWORD])),
        (SWORD, RACK, ids(&[RACK, SWORD])),
        (RACK, RACK, ids(&[RACK, SWORD])),
    ] {
        let context = format!("{given} given, the sword holds {held}");
        let (mut whole, one) = with_a_crate_holding(given);
        let looped = with_a_sword_holding(&whole, held);

        let looped = assert_gone_without(&mut whole, looped, &lacks, &context);

        let asleep = assert_dormant(&looped, one, given);
        assert_eq!(dormant_in(&looped, None), [asleep], "{context}");
    }
}

/// **A level that links to stamps in a loop loads without them**, and has them back once they are
/// mended.
#[test]
fn a_level_linking_to_stamps_in_a_loop_is_whole_once_they_are_mended() {
    for (laid, held, lacks) in [
        (SWORD, SWORD, ids(&[SWORD])),
        (SWORD, RACK, ids(&[RACK, SWORD])),
        (RACK, RACK, ids(&[RACK, SWORD])),
        (RACK, SWORD, ids(&[SWORD])),
    ] {
        let context = format!("{laid} in the level, the sword holds {held}");
        let whole = with_the_mod();
        author_with_a(&whole, HOUSE, laid);
        let mut whole = start(whole, HOUSE);
        let looped = with_a_sword_holding(&whole, held);

        let looped = assert_gone_without(&mut whole, looped, &lacks, &context);

        assert_eq!(dormant_in(&looped, None).len(), 1, "{context}: its keeper");
    }
}

/// **A sound stamp that holds one in a loop sleeps for lack of that one**, not of itself: it is
/// what the player is told to mend.
#[test]
fn a_stamp_holding_one_in_a_loop_lacks_that_one() {
    let (mut whole, rack) = with_a_crate_holding(RACK);
    let looped = with_a_sword_holding(&whole, SWORD);

    let looped = assert_gone_without(&mut whole, looped, &ids(&[SWORD]), "a rack given");

    assert_dormant(&looped, rack, SWORD);
}
