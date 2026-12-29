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

//! The stamps as they were when a save was asked for, whatever became of them since.

use super::*;
use crate::scene::{capture_save, FrozenStamps, SaveRecord};

/// The stamps `running` stands on now, the others to be read from its files.
fn frozen(running: &Running) -> FrozenStamps {
    FrozenStamps::of(&running.revisions, running.shelf.clone())
}

#[test]
fn a_frozen_stamp_is_the_revision_held_whatever_its_file_becomes() {
    let mut running = Running::new();
    let first = a_crate();
    let stamp = running.stamp(first.clone());
    running.lay(stamp);
    let reads = running.shelf.reads();

    let frozen = frozen(&running);
    running.edit(stamp, renamed(&first, 1, "chest"));
    running.follow();
    let reads_since = running.shelf.reads();
    assert!(reads_since > reads, "the follow read the file");

    let now = running.stamps().stamp(stamp).expect("held");
    assert_ne!(now, first, "the world follows the file");
    assert_eq!(frozen.stamp(stamp), Ok(first));
    assert_eq!(running.shelf.reads(), reads_since, "no file is read");
}

/// Frozen after the fact: from what was held at a former moment, not from what is held now.
#[test]
fn stamps_are_frozen_as_they_were_held_at_a_former_moment() {
    let mut running = Running::new();
    let first = a_crate();
    let stamp = running.stamp(first.clone());
    running.lay(stamp);
    let held = running.revisions.held_now();
    running.edit(stamp, renamed(&first, 1, "chest"));
    running.follow();

    let then = FrozenStamps::then(held, running.shelf.clone());

    assert_eq!(then.stamp(stamp), Ok(first.clone()));
    assert_ne!(frozen(&running).stamp(stamp), Ok(first), "premise");
}

#[test]
fn a_frozen_stamp_outlives_the_revisions_it_was_taken_from() {
    let mut running = Running::new();
    let first = a_crate();
    let stamp = running.stamp(first.clone());
    running.lay(stamp);

    let frozen = frozen(&running);
    running.revisions.clear();
    running.shelf.remove(stamp);

    assert!(!running.revisions.holds(stamp));
    assert_eq!(frozen.stamp(stamp), Ok(first));
}

/// Reading one frozen does not have the running world hold it.
#[test]
fn a_stamp_no_revision_was_held_of_is_read_from_the_library() {
    let running = Running::new();
    let frozen = frozen(&running);
    let record = a_crate();
    let stamp = running.stamp(record.clone());

    assert_eq!(frozen.stamp(stamp), Ok(record.clone()));
    assert!(!running.revisions.holds(stamp));

    let missing = AssetUUID::new();
    let refused = frozen.stamp(missing);
    assert_eq!(refused, Err(format!("no file for {missing}")));
}

/// A file read once stands for the whole save, its refusal too: one save never holds two
/// answers for one stamp.
#[test]
fn a_stamp_read_from_the_library_stays_as_it_was_first_read() {
    let running = Running::new();
    let (first, second) = (a_crate(), renamed(&a_crate(), 1, "chest"));
    let (read, refused) = (running.stamp(first.clone()), running.stamp(first.clone()));
    let frozen = frozen(&running);
    running.shelf.remove(refused);

    let refusal = frozen.stamp(refused);
    assert!(refusal.is_err(), "its file is gone");
    assert_eq!(frozen.stamp(read), Ok(first.clone()));
    let reads = running.shelf.reads();
    running.edit(read, second.clone());
    running.edit(refused, second);

    assert_eq!(frozen.stamp(read), Ok(first));
    assert_eq!(frozen.stamp(refused), refusal);
    assert_eq!(running.shelf.reads(), reads, "no file is read again");
}

/// What the running world comes to hold later is not what was held then.
#[test]
fn a_stamp_laid_since_is_read_from_the_library() {
    let mut running = Running::new();
    let first = a_crate();
    let stamp = running.stamp(first.clone());
    let frozen = frozen(&running);

    running.lay(stamp);
    let newer = renamed(&first, 2, "cover");
    running.edit(stamp, newer.clone());

    assert_eq!(running.stamps().stamp(stamp), Ok(first), "as it was laid");
    assert_eq!(frozen.stamp(stamp), Ok(newer), "as its file stands");
}

fn save(world: &World, level: &SceneRecord, stamps: &dyn StampSource) -> SaveRecord {
    capture_save(world, AssetUUID::new_v5("level"), level, stamps).expect("the game saves")
}

/// An imprint the game made links to its stamp by how it differs from it: read against the
/// newer file, the save would say the player undid what the author did.
#[test]
fn a_stamp_that_moves_on_after_the_photo_does_not_change_the_save() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (holder, _) = running.holding(inner, "the held crate");
    let outer = running.stamp(holder);
    let level = running.captured();
    let root = running.lay(outer);
    let lone = running.lay(inner);
    let lid = running.part(lone, 2);
    running.rename(lid, "a lid of its own");
    running.rename(root, "a holder of its own");

    let photo = running.world.photo();
    let stamps = frozen(&running);
    let expected = save(&running.world, &level, &running.stamps());
    assert_eq!(expected.imprints.len(), 2, "both are links");

    let newer = with_part(&renamed(&running.shelf.file(inner), 2, "cover"), 3, "lock");
    running.edit(inner, newer);
    running.follow();
    assert_eq!(running.children(lone), ["a lid of its own", "lock"]);

    assert_eq!(save(&photo, &level, &stamps), expected);
    // Its stamps gone altogether, it is the same still.
    running.shelf.remove(inner);
    running.shelf.remove(outer);
    running.revisions.clear();
    assert_eq!(save(&photo, &level, &stamps), expected);
}
