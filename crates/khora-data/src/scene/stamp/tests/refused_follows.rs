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

//! Follows that cannot land, whole or in part, and what they leave.

use khora_core::script::ScriptValue;

use super::revisions::hold_again;
use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};
use crate::scene::sheet::tests::assert_same_world;

/// A crate whose lid holds a component nobody knows.
fn of_an_unknown_component() -> SceneRecord {
    let mut record = a_crate();
    for page in &mut record.pages {
        for name in page.components.iter_mut().filter(|name| *name == "Name") {
            *name = "NoSuchComponent".to_owned();
        }
    }
    record
}

/// Registers a component no stamp holds: the world's components change.
fn declare(world: &mut World) {
    let amount = PackedField {
        name: "amount".to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(0),
    };
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "FollowedCharge".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::new(vec![amount]).expect("a valid layout"),
        })
        .expect("the name is free");
}

/// A file gone, one naming an unknown component, one holding itself: its
/// imprints stay as they were, the others follow.
#[test]
fn a_stamp_that_cannot_be_followed_is_set_aside() {
    for case in ["gone", "unknown", "itself"] {
        let mut running = Running::new();
        let (good, bad) = (running.stamp(a_crate()), running.stamp(a_crate()));
        let (followed, left) = (running.lay(good), running.lay(bad));
        match case {
            "gone" => running.shelf.remove(bad),
            "unknown" => running.shelf.write(bad, of_an_unknown_component()),
            _ => {
                let (itself, _) = running.holding(bad, "itself");
                running.shelf.write(bad, itself);
            }
        }
        running.shelf.write(good, renamed(&a_crate(), 2, "new lid"));
        running.revisions.note_changed([good, bad]);

        let outcome = running.follow();

        assert_eq!(outcome.followed, [good], "{case}");
        let [(stamp, reason)] = outcome.refused.as_slice() else {
            panic!("{case}: {:?}", outcome.refused);
        };
        assert_eq!(*stamp, bad, "{case}");
        assert!(!reason.is_empty(), "{case}");
        assert_eq!(running.revisions.refusals(), outcome.refused, "{case}");
        assert_eq!(running.name(running.part(followed, 2)), "new lid");
        assert_eq!(running.name(left), "crate", "{case}");
        assert_eq!(running.name(running.part(left, 2)), "lid", "{case}");
        assert_eq!(running.stamps().stamp(bad), Ok(a_crate()), "{case}");
        assert!(running.revisions.is_stale(bad), "{case}: its file is newer");
        assert!(!running.revisions.is_stale(good), "{case}");
    }
}

/// Asked again at each frame, a broken file would be read for ever.
#[test]
fn a_refused_stamp_waits_for_a_change_then_follows() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    running.shelf.remove(stamp);
    running.revisions.note_changed([stamp]);
    assert_eq!(running.follow().followed, []);

    running.asks_for_nothing();
    assert_eq!(running.revisions.refusals().len(), 1);

    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));
    let outcome = running.follow();

    assert_eq!(outcome.followed, [stamp]);
    assert_eq!(running.revisions.refusals(), []);
    assert_eq!(running.name(running.part(root, 2)), "new lid");
}

/// The file that arrives is not the refused one: it is a stamp it holds.
#[test]
fn a_refused_stamp_is_tried_again_when_any_file_changes() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let inner = running.stamp(a_crate());
    let (holder, nested) = running.holding(inner, "held");
    let inner_file = running.shelf.file(inner);
    running.shelf.remove(inner);
    running.edit(stamp, holder);
    let outcome = running.follow();
    assert_eq!(outcome.followed, []);
    assert_eq!(outcome.refused[0].0, stamp);
    assert_eq!(running.name(root), "crate");

    running.edit(inner, inner_file);
    let outcome = running.follow();

    assert!(outcome.followed.contains(&stamp), "{outcome:?}");
    assert_eq!(running.revisions.refusals(), []);
    assert_eq!(running.name(root), "holder");
    let nested = running.nested_part(root, nested);
    assert_eq!(running.name(nested), "held");
}

#[test]
fn a_refused_stamp_no_imprint_uses_is_forgotten() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    running.shelf.remove(stamp);
    running.revisions.note_changed([stamp]);
    running.follow();

    running.world.despawn_subtree(root);
    running.asks_for_nothing();

    assert!(!running.revisions.holds(stamp));
    assert_eq!(running.revisions.refusals(), []);
}

/// It holds the stamp followed, and stands on its former revision: half the
/// world would follow. Nothing does, and the next follow moves all.
#[test]
fn an_outer_stamp_laid_meanwhile_makes_the_follow_wait() {
    let mut running = Running::new();
    let inner = running.stamp(a_crate());
    let (holder, nested) = running.holding(inner, "held");
    let outer = running.stamp(holder);
    let alone = running.lay(inner);
    running.edit(inner, renamed(&a_crate(), 2, "new lid"));
    let prepared = running.prepared().expect("a follow is asked for");
    let holding = running.lay(outer);
    let before = running.captured();

    let outcome = prepared.commit(&mut running.world);

    assert_eq!(outcome, FollowOutcome::default());
    assert_same_world(&running.captured(), &before);
    assert!(running.revisions.is_stale(inner));
    assert_eq!(running.stamps().stamp(inner), Ok(a_crate()));

    assert_eq!(running.follow().followed, [inner]);
    let nested = running.nested_part(holding, nested);
    for root in [alone, nested] {
        assert_eq!(running.name(running.part(root, 2)), "new lid");
    }
}

/// Its stamp was read by the follow under way: it moves with the others.
#[test]
fn another_imprint_of_the_stamp_laid_meanwhile_follows_too() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    running.lay(stamp);
    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));
    let prepared = running.prepared().expect("a follow is asked for");
    let meanwhile = running.lay(stamp);

    let outcome = prepared.commit(&mut running.world);

    assert_eq!(outcome.followed, [stamp]);
    assert_eq!(running.name(running.part(meanwhile, 2)), "new lid");
}

/// Read against components the world does not have any longer: nothing is
/// written, and the stamps stay to be followed.
#[test]
fn a_follow_read_before_the_components_changed_writes_nothing() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));
    let prepared = running.prepared().expect("a follow is asked for");
    let lease = prepared.lease();
    assert!(lease.holds());
    declare(&mut running.world);
    running.world.load_catalog();
    let before = running.captured();

    assert!(!lease.holds());
    let outcome = prepared.commit(&mut running.world);

    assert_eq!(outcome.followed, []);
    assert_same_world(&running.captured(), &before);
    assert!(running.revisions.is_stale(stamp));
    assert_eq!(running.follow().followed, [stamp]);
    assert_eq!(running.name(running.part(root, 2)), "new lid");
}

/// A world gone back meanwhile stands on other revisions than the follow read.
#[test]
fn a_follow_holds_no_more_once_the_revisions_moved() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    running.lay(stamp);
    running.edit(stamp, renamed(&a_crate(), 2, "new lid"));
    let prepared = running.prepared().expect("a follow is asked for");
    let lease = prepared.lease();
    assert!(lease.holds());

    hold_again(&running.revisions, [(stamp, &a_crate())]);

    assert!(!lease.holds());
    khora_core::lane::Staged::abandon(prepared);
    assert_eq!(running.follow().followed, [stamp]);
}

/// `record` with the name of its lid a number: it reads as a file, not as a component.
fn with_a_damaged_value(record: &SceneRecord) -> SceneRecord {
    let mut record = record.clone();
    for page in &mut record.pages {
        let named = page.components.iter().position(|name| name == "Name");
        let row = page.rows.iter().position(|part| *part == id(2));
        if let (Some(column), Some(row)) = (named, row) {
            page.columns[column][row] = crate::scene::record::Record::Bool(true).into();
        }
    }
    record
}

/// It fails as the imprints are read, not as its file is.
#[test]
fn a_stamp_whose_value_does_not_read_keeps_no_other_from_following() {
    let mut running = Running::new();
    let (good, bad) = (running.stamp(a_crate()), running.stamp(a_crate()));
    let (followed, left) = (running.lay(good), running.lay(bad));
    running.shelf.write(bad, with_a_damaged_value(&a_crate()));
    running.shelf.write(good, renamed(&a_crate(), 2, "new lid"));
    running.revisions.note_changed([good, bad]);

    let outcome = running.follow();

    let refused: Vec<AssetUUID> = outcome.refused.iter().map(|(stamp, _)| *stamp).collect();
    assert_eq!(running.name(running.part(left, 2)), "lid");
    assert_eq!(refused, [bad], "{:?}", outcome.refused);
    assert_eq!(outcome.followed, [good]);
    assert_eq!(running.name(running.part(followed, 2)), "new lid");
}

/// The file it lacked came after it was read, before its refusal was noted.
#[test]
fn a_file_that_arrives_while_a_follow_is_under_way_has_the_refused_stamp_tried_again() {
    let mut running = Running::new();
    let stamp = running.stamp(a_crate());
    let root = running.lay(stamp);
    let inner = running.stamp(a_crate());
    let (holder, _) = running.holding(inner, "held");
    let inner_file = running.shelf.file(inner);
    running.shelf.remove(inner);
    running.edit(stamp, holder);
    let prepared = running.prepared().expect("a follow is asked for");

    running.edit(inner, inner_file);
    let outcome = prepared.commit(&mut running.world);
    assert_eq!(outcome.refused[0].0, stamp);

    let retried = running
        .prepared()
        .expect("the refused stamp is tried again");
    assert_eq!(retried.commit(&mut running.world).followed, [stamp]);
    assert_eq!(running.name(root), "holder");
}
