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

//! Which revision of a stamp a world reads, and how long it is held.

use std::sync::Barrier;

use super::*;
use crate::scene::sheet::tests::assert_same_world;

/// A stamp that is read, whatever it is asked for.
fn read_as(record: &SceneRecord) -> impl FnOnce() -> Result<SceneRecord, String> + '_ {
    || Ok(record.clone())
}

/// Goes back to a moment `revisions` held each of `stamps` as that record.
pub(super) fn hold_again<'r>(
    revisions: &StampRevisions,
    stamps: impl IntoIterator<Item = (AssetUUID, &'r SceneRecord)>,
) {
    let then = StampRevisions::new();
    for (stamp, record) in stamps {
        then.as_laid(stamp, read_as(record)).expect("read");
    }
    revisions.put_back(&then.held_now());
}

/// The held record, read as one that must not be read again.
#[track_caller]
fn held(revisions: &StampRevisions, stamp: AssetUUID) -> SceneRecord {
    revisions
        .as_laid(stamp, || panic!("{stamp} is read again"))
        .expect("it is held")
}

#[test]
fn a_stamp_read_twice_is_the_one_first_read() {
    let revisions = StampRevisions::new();
    let (stamp, other) = (AssetUUID::new(), AssetUUID::new());
    let first = a_crate();
    assert!(!revisions.holds(stamp));

    let given = revisions.as_laid(stamp, read_as(&first)).expect("read");

    assert_eq!(given, first);
    assert!(revisions.holds(stamp) && !revisions.holds(other));
    assert!(!revisions.is_stale(stamp));
    assert_eq!(held(&revisions, stamp), first);
}

#[test]
fn a_stamp_that_does_not_read_is_not_held() {
    let revisions = StampRevisions::new();
    let stamp = AssetUUID::new();

    let refused = revisions.as_laid(stamp, || Err("a broken file".to_owned()));

    assert_eq!(refused, Err("a broken file".to_owned()));
    assert!(!revisions.holds(stamp));
    let repaired = a_crate();
    let given = revisions.as_laid(stamp, read_as(&repaired));
    assert_eq!(given, Ok(repaired), "it is read again");
}

/// Each thread reads a file of its own, all at once: they lay one revision.
#[test]
fn threads_reading_a_stamp_at_once_are_given_one_revision() {
    for _ in 0..50 {
        let revisions = StampRevisions::new();
        let stamp = AssetUUID::new();
        let start = Barrier::new(4);
        let given: Vec<SceneRecord> = std::thread::scope(|scope| {
            let readers: Vec<_> = (0..4)
                .map(|n| {
                    let (revisions, start) = (&revisions, &start);
                    scope.spawn(move || {
                        let file = renamed(&a_crate(), 1, &format!("read by {n}"));
                        start.wait();
                        revisions.as_laid(stamp, || Ok(file)).expect("read")
                    })
                })
                .collect();
            let given = readers.into_iter().map(|reader| reader.join());
            given.map(|record| record.expect("it read")).collect()
        });
        let laid = held(&revisions, stamp);
        for record in given {
            assert_eq!(record, laid);
        }
    }
}

/// A stamp read while another is: no lock is held across a read.
#[test]
fn a_stamp_may_be_read_while_another_is() {
    let revisions = StampRevisions::new();
    let (outer, inner) = (AssetUUID::new(), AssetUUID::new());

    let given = revisions.as_laid(outer, || {
        revisions.as_laid(inner, || Ok(a_crate()))?;
        assert!(revisions.holds(inner) && !revisions.holds(outer));
        Ok(renamed(&a_crate(), 1, "outer"))
    });

    assert_eq!(given.expect("read"), held(&revisions, outer));
    assert_eq!(held(&revisions, inner), a_crate());
}

/// What was read may be the former file: it is held, and followed later.
#[test]
fn a_file_changed_while_it_is_read_is_held_stale() {
    let revisions = StampRevisions::new();
    let stamp = AssetUUID::new();

    let given = revisions.as_laid(stamp, || {
        revisions.note_changed([stamp]);
        Ok(a_crate())
    });

    assert_eq!(given, Ok(a_crate()));
    assert!(revisions.holds(stamp));
    assert!(revisions.is_stale(stamp));
}

#[test]
fn a_change_makes_the_held_revisions_stale_and_no_other() {
    let revisions = StampRevisions::new();
    let [changed, unchanged, unread] = std::array::from_fn(|_| AssetUUID::new());
    for stamp in [changed, unchanged] {
        revisions.as_laid(stamp, || Ok(a_crate())).expect("read");
    }

    revisions.note_changed([changed, unread]);

    assert!(revisions.is_stale(changed));
    assert!(!revisions.is_stale(unchanged));
    assert!(!revisions.is_stale(unread) && !revisions.holds(unread));
    assert_eq!(held(&revisions, changed), a_crate(), "still the one laid");
    revisions.as_laid(unread, || Ok(a_crate())).expect("read");
    assert!(
        !revisions.is_stale(unread),
        "read after its change, it is the file"
    );
}

#[test]
fn stamps_held_again_take_the_place_of_the_held_ones_and_are_stale() {
    let revisions = StampRevisions::new();
    let [held_before, new, other] = std::array::from_fn(|_| AssetUUID::new());
    for stamp in [held_before, other] {
        revisions.as_laid(stamp, || Ok(a_crate())).expect("read");
    }
    let former = renamed(&a_crate(), 1, "former");

    hold_again(&revisions, [(held_before, &former), (new, &former)]);

    for stamp in [held_before, new] {
        assert_eq!(held(&revisions, stamp), former);
        assert!(revisions.is_stale(stamp));
    }
    assert_eq!(held(&revisions, other), a_crate());
    assert!(!revisions.is_stale(other));
}

#[test]
fn cleared_revisions_are_read_again() {
    let revisions = StampRevisions::new();
    let stamp = AssetUUID::new();
    revisions.as_laid(stamp, || Ok(a_crate())).expect("read");
    revisions.note_changed([stamp]);

    revisions.clear();

    assert!(!revisions.holds(stamp) && !revisions.is_stale(stamp));
    let other_project = renamed(&a_crate(), 1, "another project's");
    let given = revisions.as_laid(stamp, read_as(&other_project));
    assert_eq!(given, Ok(other_project.clone()));
}

/// A first reading moves nothing: a load would else make itself outdated.
#[test]
fn the_generation_moves_when_a_held_revision_gives_way() {
    let mut running = Running::new();
    let revisions = running.revisions.clone();
    let stamp = running.stamp(a_crate());
    let start = revisions.generation();
    let root = running.lay(stamp);
    assert_eq!(revisions.generation(), start, "read for the first time");

    let mut last = start;
    let mut moved = |what: &str| {
        let now = revisions.generation();
        assert_ne!(now, last, "{what}");
        last = now;
    };
    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));
    running.follow();
    moved("a revision was replaced");
    hold_again(&revisions, [(stamp, &a_crate())]);
    moved("a revision was held again");
    running.world.despawn_subtree(root);
    running.asks_for_nothing();
    moved("a revision was dropped");
    running.lay(stamp);
    revisions.clear();
    moved("every revision was forgotten");
}

#[test]
fn a_file_that_says_the_same_moves_no_generation() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let before = running.revisions.generation();
    let captured = running.captured();

    running.edit(stamp, a_crate());
    let outcome = running.follow();

    assert_eq!(outcome.followed, [stamp]);
    assert!(outcome.report.is_clean(), "{outcome:?}");
    assert!(!running.revisions.is_stale(stamp));
    assert_eq!(running.revisions.generation(), before);
    assert_eq!(running.captured(), captured);
    assert!(running.world.contains(root));
}

/// Nothing uses it, and its file is newer: the next one to lay it reads the file.
#[test]
fn a_stale_revision_no_imprint_uses_is_dropped() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let newer = renamed(&a_crate(), 1, "newer");
    running.edit(stamp, newer);
    running.world.despawn_subtree(root);

    running.asks_for_nothing();

    assert!(!running.revisions.holds(stamp) && !running.revisions.is_stale(stamp));
    let root = running.lay(stamp);
    assert_eq!(running.name(root), "newer");
}

/// A load under way may have just read it, and land its imprints later.
#[test]
fn an_unused_revision_of_an_unchanged_file_is_kept() {
    let running = Running::new();
    let stamp = running.stamp(a_crate());
    let stamps = running.stamps();
    stamps.stamp(stamp).expect("read by a load under way");
    let generation = running.revisions.generation();

    for _ in 0..3 {
        running.asks_for_nothing();
    }

    assert!(running.revisions.holds(stamp));
    assert_eq!(running.revisions.generation(), generation);
    assert_eq!(held(&running.revisions, stamp), a_crate());
}

/// An imprint of the outer stamp was laid from the inner one too.
#[test]
fn a_stamp_inside_a_used_one_is_used() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (holder, _) = running.holding(inner, "held");
    let outer = running.stamp(holder);
    running.lay(outer);

    running.edit(inner, renamed(&a_crate(), 2, "new lid"));

    let outcome = running.follow();
    assert_eq!(outcome.followed, [inner]);
    assert!(running.revisions.holds(inner) && running.revisions.holds(outer));
}

/// `LaidStamps` gives what was laid, and says what the file holds when asked.
#[test]
fn laid_stamps_give_the_held_revision_and_the_file_apart() {
    let running = Running::new();
    let stamp = running.stamp(a_crate());
    let stamps = running.stamps();
    assert_eq!(stamps.stamp(stamp), Ok(a_crate()));
    let newer = renamed(&a_crate(), 1, "newer");
    running.edit(stamp, newer.clone());
    let read = running.shelf.reads();

    assert_eq!(stamps.stamp(stamp), Ok(a_crate()));
    assert_eq!(running.shelf.reads(), read, "held: no file is read");
    assert_eq!(stamps.stamp_now(stamp), Ok(newer));

    let former = renamed(&a_crate(), 1, "former");
    hold_again(&running.revisions, [(stamp, &former)]);
    assert_eq!(stamps.stamp(stamp), Ok(former));
    assert!(running.revisions.is_stale(stamp));
    running.shelf.remove(stamp);
    assert!(stamps.stamp_now(stamp).is_err());
}

/// The world is laid from the held revision, whatever the file became.
#[test]
fn an_imprint_laid_beside_a_newer_file_is_laid_as_the_others_were() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let first = running.lay(stamp);
    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));

    let second = running.lay(stamp);

    for root in [first, second] {
        assert_eq!(running.name(running.part(root, 2)), "lid");
    }
    running.follow();
    for root in [first, second] {
        assert_eq!(running.name(running.part(root, 2)), "new lid");
    }
    let stamps = running.stamps();
    let laid = stamps.stamp(stamp).expect("held");
    assert_same_world(&laid, &running.shelf.file(stamp));
}

/// It ends during another reading, which keeps the change it saw.
#[test]
fn a_change_during_a_read_is_kept_when_a_forgotten_read_ends() {
    use std::sync::mpsc::channel;
    let revisions = StampRevisions::new();
    let stamp = AssetUUID::new();
    let (began, has_begun) = channel::<()>();
    let (finish, may_finish) = channel::<()>();
    let shared = &revisions;
    std::thread::scope(|scope| {
        let forgotten = scope.spawn(move || {
            let read = || {
                began.send(()).expect("the test waits");
                may_finish.recv().expect("the test says when");
                Ok(a_crate())
            };
            shared.as_laid(stamp, read).expect("read")
        });
        has_begun.recv().expect("it reads");
        revisions.clear();
        let read = || {
            finish.send(()).expect("it waits");
            forgotten.join().expect("the reader panicked");
            revisions.note_changed([stamp]);
            Ok(a_crate())
        };
        revisions.as_laid(stamp, read).expect("read");
    });

    assert!(
        revisions.is_stale(stamp),
        "what is held may be the former file"
    );
}

/// Going back to a moment holds the revisions of that moment: one replaced since is the former
/// again, and stale so that a follow reads its file; the others are not to be read again.
#[test]
fn revisions_put_back_are_those_held_then_and_only_the_replaced_are_stale() {
    let revisions = StampRevisions::new();
    let (edited, untouched, since) = (AssetUUID::new(), AssetUUID::new(), AssetUUID::new());
    let (first, second) = (a_crate(), SceneRecord::default());
    for stamp in [edited, untouched] {
        revisions.as_laid(stamp, read_as(&first)).expect("read");
    }
    let then = revisions.held_now();

    hold_again(&revisions, [(edited, &second)]);
    revisions.as_laid(since, read_as(&second)).expect("read");
    assert_eq!(held(&revisions, edited), second, "premise");
    let generation = revisions.generation();

    revisions.put_back(&then);

    assert_eq!(held(&revisions, edited), first);
    assert_eq!(held(&revisions, untouched), first);
    assert!(revisions.is_stale(edited) && !revisions.is_stale(untouched));
    assert!(revisions.holds(since), "one read since is still right");
    assert_ne!(revisions.generation(), generation);
}
