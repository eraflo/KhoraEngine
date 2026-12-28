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

//! Imprints as real files hold them: detached, saved again, in another encoding, over an edited stamp.

use super::*;
use crate::scene::merge::tests::fixtures::MergeFriend;
use crate::scene::{detach_imprint, LeafPath, LeafStep, MsgPackEncoding, TextEncoding};
use khora_macros::Component;

/// An edit that makes the imprint plain entities.
fn detach() -> Edit {
    Box::new(|world| {
        let root = piece(world, 1);
        assert!(detach_imprint(world, root), "no imprint of its own");
    })
}

/// An edit that hangs the piece `n` from the piece `parent`.
fn hang_piece_from(n: u64, parent: u64) -> Edit {
    Box::new(move |world| {
        let (entity, parent) = (piece(world, n), piece(world, parent));
        assert!(world.set_parent(entity, Some(parent)));
    })
}

/// An edit of the `plate` the handle's script component holds.
fn plate(value: i64) -> Edit {
    Box::new(move |world| {
        let handle = piece(world, 4);
        let key = world.components().key_named(GUARD).expect("declared");
        let vtable = world.components().vtable(key).expect("declared");
        let layout = vtable.columns.packed().expect("a script's");
        let slot = layout.slot_of("plate").expect("a field of it");
        let mut row = world.row_mut(handle, key).expect("it guards");
        let value = ScriptValue::Int(value);
        row.set_field(slot, &value).expect("the value fits");
    })
}

/// An edit of the `weight` in the piece `n`'s purse, which merges by adding up.
fn weigh(n: u64, weight: f32) -> Edit {
    change_piece(n, move |held: &mut MergePurse| held.weight = weight)
}

/// `scene` written in `encoding` and read back.
fn through(encoding: &dyn SceneEncoding, scene: &SceneRecord) -> SceneRecord {
    let bytes = encoding.encode(scene).expect("the scene encodes");
    encoding.decode(&bytes).expect("the scene decodes")
}

/// Whether a conflict of `merge` or the load of its record speaks of the piece `n`.
fn is_told(merge: &SceneMerge, n: u64) -> bool {
    let (_, said) = expand_reporting(&merge.record, &shelf()).expect("it expands");
    let mut conflicts = merge.conflicts.iter();
    conflicts.any(|conflict| conflict.entity == part(n))
        || said.iter().any(|entry| entry.entity == Some(part(n)))
}

/// Asserts the merge of an imprint `erased` by one side and the same in `alone` leaves it gone.
#[track_caller]
fn assert_gone(base: &SceneRecord, erased: &SceneRecord, alone: &SceneRecord) {
    for (ours, theirs) in [(erased, alone), (alone, erased)] {
        let merge = merged(base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert!(merge.record.imprints.is_empty());
    }
}

/// Neither member is an entity of the scene, and both are the stamp's: the scene must open all the same.
#[test]
fn two_members_hung_from_each_other_still_open() {
    let base = base();
    let ours = resaved(&base, &[&hang_piece_from(2, 4)]);
    let theirs = resaved(&base, &[&hang_piece_from(4, 2)]);
    for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
        let merge = merged(&base, ours, theirs);
        let world = opened(&laid(&merge.record));
        assert_eq!(world.iter_entities().count(), 6);
        let is_loop_told = is_told(&merge, 2) || is_told(&merge, 4);
        assert!(is_loop_told, "a move is undone without a word");
    }
}

/// The members a detached imprint leaves in the scene are not laid beside the link the merge keeps.
#[test]
fn an_imprint_detached_here_and_edited_there_opens_as_ours() {
    let base = base();
    let detached = resaved(&base, &[&detach()]);
    assert!(detached.imprints.is_empty());
    for edit in [rename_piece(2, "cover"), erase_piece(4)] {
        let edited = resaved(&base, &[&edit]);
        for (ours, theirs) in [(&detached, &edited), (&edited, &detached)] {
            let merge = merged(&base, ours, theirs);
            assert_eq!(
                places(&merge.conflicts),
                [(id(ROOT), "Imprint", "", BothChanged)]
            );
            assert_opens_as(&merge.record, ours);
        }
    }
}

/// The imprint comes back for the other's edit, and its own lid with it: over the one moved out.
#[test]
fn a_member_moved_out_of_an_imprint_then_erased_is_kept_or_told() {
    let base = base();
    let kept_lid = [
        &hang_piece(2, Some(10)),
        &rename_piece(2, "shelf"),
        &erase_piece(1),
    ];
    let without = resaved(&base, &kept_lid);
    assert!(without.imprints.is_empty());
    let edited = resaved(&base, &[&rename_piece(4, "grip")]);
    for (ours, theirs) in [(&without, &edited), (&edited, &without)] {
        let merge = merged(&base, ours, theirs);
        let world = opened(&laid(&merge.record));
        let name = world.get::<Name>(piece(&world, 2)).map(Name::as_str);
        assert!(
            name == Some("shelf") || is_told(&merge, 2),
            "the lid is {name:?}: {:?}",
            merge.conflicts
        );
    }
}

/// Only the common version still holds the script's component: there is nothing left to refuse.
#[test]
fn a_script_component_both_sides_let_go_does_not_refuse_the_merge() {
    let base = resaved(&base(), &[&plate(9)]);
    for edit in [erase_piece(1), erase_piece(4), plate(1)] {
        let ours = resaved(&base, &[&edit]);
        let theirs = resaved(&base, &[&edit, &rename(10, "hall")]);
        let merge = merged(&base, &ours, &theirs);
        assert_eq!(merge.conflicts, []);
        assert_opens_as(&merge.record, &theirs);
    }
}

/// A text file holds a decimal and a map where a compact one holds a float and a struct.
#[test]
fn an_imprint_in_another_encoding_is_no_change() {
    let wide = change_piece(2, |held: &mut Transform| held.scale.x = 2.1);
    let base = resaved(&base(), &[&weigh(2, 0.1), &wide]);
    let without = resaved(&base, &[&erase_piece(1)]);
    let edited = resaved(&base, &[&weigh(2, 0.5)]);
    let encodings: [&dyn SceneEncoding; 3] = [&CompactEncoding, &MsgPackEncoding, &TextEncoding];
    for encoding in encodings {
        let same = through(encoding, &base);
        for (ours, theirs) in [(&same, &edited), (&edited, &same)] {
            let merge = merged(&base, ours, theirs);
            assert_eq!(merge.conflicts, [], "{}", encoding.id());
            let world = opened(&laid(&merge.record));
            let lid = piece(&world, 2);
            let weight = world.get::<MergePurse>(lid).map(|held| held.weight);
            let scale = world.get::<Transform>(lid).map(|held| held.scale.x);
            assert_eq!((weight, scale), (Some(0.5), Some(2.1)));
        }
        assert_gone(&base, &without, &same);
    }
}

/// The rule is the field's, whatever the file its value was read from.
#[test]
fn a_members_weight_adds_up_in_every_encoding() {
    let base = base();
    let [ours, theirs] = [0.5, 0.25].map(|weight| resaved(&base, &[&weigh(2, weight)]));
    let encodings: [&dyn SceneEncoding; 3] = [&CompactEncoding, &MsgPackEncoding, &TextEncoding];
    for encoding in encodings {
        let [base, ours, theirs] = [&base, &ours, &theirs].map(|one| through(encoding, one));
        let merge = merged(&base, &ours, &theirs);
        assert_eq!(merge.conflicts, [], "{}", encoding.id());
        let world = opened(&laid(&merge.record));
        let purse = world.get::<MergePurse>(piece(&world, 2)).expect("a purse");
        assert_eq!(purse.weight, 0.75);
    }
}

/// A merge lists what a sheet holds in an order of its own, which the next save does not keep.
#[test]
fn an_imprint_saved_again_after_a_merge_is_no_change() {
    let start = base();
    let span = |n| give_piece(n, MergeSpan::new(1.0, 2.0, ""));
    let ours = resaved(&start, &[&span(4)]);
    let theirs = resaved(&start, &[&span(2), &span(3)]);
    let base = merged(&start, &ours, &theirs).record;
    let again = resaved(&base, &[]);
    assert_opens_as(&again, &base);
    assert_gone(&base, &resaved(&base, &[&erase_piece(1)]), &again);
}

/// `NaN` is not equal to itself, yet left alone it is the same value.
#[test]
fn an_imprint_holding_no_number_is_no_change() {
    let base = resaved(&base(), &[&weigh(2, f32::NAN)]);
    assert_gone(&base, &resaved(&base, &[&erase_piece(1)]), &base);
}

/// `-0.0` equals `0.0`, yet an author who wrote one over the other changed the value.
#[test]
fn a_zero_of_the_other_sign_on_a_member_is_a_change() {
    let base = base();
    let weightless = after(
        &a_crate(),
        &[&change(2, |held: &mut MergePurse| held.weight = 1.0)],
    );
    let mut shelf = shelf();
    shelf.0.insert(stamp("crate"), weightless);
    let save = |weight: f32| {
        let laid = expand(&base, &shelf).expect("the scene expands");
        collapse(&after(&laid, &[&weigh(2, weight)]), &shelf).expect("the scene collapses")
    };
    let (still, moved) = (save(0.0), save(-0.0));
    let merge = merged(&still, &still, &moved);
    assert_eq!(merge.conflicts, []);
    let world = opened(&expand(&merge.record, &shelf).expect("the scene expands"));
    let purse = world.get::<MergePurse>(piece(&world, 2)).expect("a purse");
    assert!(purse.weight.is_sign_negative(), "theirs is lost");
}

/// The yard hung from a crate both sides still have: the other crate's return is not its own.
#[test]
fn what_was_erased_beside_an_unrelated_imprint_stays_gone_or_is_told() {
    let other = ROOT + 1;
    let start = with_imprint(base(), other, stamp("crate"));
    let hung: Edit = Box::new(move |world| {
        let lid = world.entity_with_id(PersistentId::within(id(other), id(2)));
        let yard = at(world, 11);
        assert!(world.set_parent(yard, Some(lid.expect("the other crate's lid"))));
    });
    let base = resaved(&start, &[&hung]);
    let without = resaved(&base, &[&erase(11), &erase_piece(1)]);
    let edited = resaved(&base, &[&rename_piece(2, "cover")]);
    for (ours, theirs) in [(&without, &edited), (&edited, &without)] {
        let merge = merged(&base, ours, theirs);
        let mut told = merge.conflicts.iter();
        assert!(
            !merge.record.entities.contains(&id(11)) || told.any(|one| one.entity == id(11)),
            "the yard is back without a word: {:?}",
            merge.conflicts
        );
    }
}

/// The lid comes back for its new name; nothing the other did speaks of the handle.
#[test]
fn a_member_erased_beside_one_that_comes_back_stays_gone_or_is_told() {
    let base = base();
    let without = resaved(&base, &[&erase_piece(4), &erase_piece(2)]);
    let edited = resaved(&base, &[&rename_piece(2, "cover")]);
    for (ours, theirs) in [(&without, &edited), (&edited, &without)] {
        let merge = merged(&base, ours, theirs);
        let world = opened(&laid(&merge.record));
        let is_gone = world.entity_with_id(part(4)).is_none();
        assert!(
            is_gone || is_told(&merge, 4),
            "the handle is back without a word: {:?}",
            merge.conflicts
        );
    }
}

/// The stamp was edited between the two saves: a checked component is written whole beside its values.
#[test]
fn a_merge_over_two_readings_of_a_stamp_does_not_depend_on_who_merges() {
    let read_from = |least: f32| {
        let mut shelf = shelf();
        let span = give(3, MergeSpan::new(least, 9.0, "a"));
        shelf.0.insert(stamp("crate"), after(&a_crate(), &[&span]));
        shelf
    };
    let save = |shelf: &Shelf, edit: &Edit| {
        let laid = expand(&base(), shelf).expect("the scene expands");
        collapse(&after(&laid, &[edit]), shelf).expect("the scene collapses")
    };
    let label = change_piece(3, |held: &mut MergeSpan| held.label = "b".to_owned());
    let long = change_piece(3, |held: &mut MergeSpan| held.greatest = 12.0);
    let ours = save(&read_from(1.0), &label);
    for edit in [&label, &long] {
        let theirs = save(&read_from(2.0), edit);
        let [here, there] = [
            merged(&base(), &ours, &theirs),
            merged(&base(), &theirs, &ours),
        ];
        assert_eq!([here.conflicts, there.conflicts], [[], []]);
        assert!(
            bytes(&here.record) == bytes(&there.record),
            "two files, by who merges"
        );
    }
}

/// A column keeps what its values were once one of them names an entity: for its other rows too.
#[test]
fn a_reference_both_moved_beside_one_theirs_moved_is_written_the_same_whoever_merges() {
    let mut shelf = shelf();
    let friends: Edit = Box::new(|world| {
        let (lid, hinge, handle) = (at(world, 2), at(world, 3), at(world, 4));
        let handle = MergeFriend {
            friend: Some(handle),
        };
        world.add_component(lid, handle).expect("it had none");
        let nobody = MergeFriend::default();
        world.add_component(hinge, nobody).expect("it had none");
    });
    shelf
        .0
        .insert(stamp("crate"), after(&a_crate(), &[&friends]));
    let befriend = |n: u64| -> Edit {
        Box::new(move |world| {
            let room = at(world, 10);
            let entity = piece(world, n);
            change_on(world, entity, |held: &mut MergeFriend| {
                held.friend = Some(room);
            });
        })
    };
    let save = |edits: &[&Edit]| {
        let laid = expand(&base(), &shelf).expect("the scene expands");
        collapse(&after(&laid, edits), &shelf).expect("the scene collapses")
    };
    let ours = save(&[&befriend(3)]);
    let theirs = save(&[&befriend(3), &befriend(2)]);
    for base in [base(), ours.clone()] {
        let [here, there] = [merged(&base, &ours, &theirs), merged(&base, &theirs, &ours)];
        assert_eq!([here.conflicts, there.conflicts], [[], []]);
        assert!(
            bytes(&here.record) == bytes(&there.record),
            "two files, by who merges"
        );
    }
}

/// The crate comes back for the lid the other erased in it, over the one kept outside.
#[test]
fn a_member_moved_out_here_and_erased_there_is_kept_or_told() {
    let base = base();
    let moved_out = [
        &hang_piece(2, Some(10)),
        &rename_piece(2, "shelf"),
        &erase_piece(1),
    ];
    let without = resaved(&base, &moved_out);
    let erased = resaved(&base, &[&erase_piece(2)]);
    for (ours, theirs) in [(&without, &erased), (&erased, &without)] {
        let merge = merged(&base, ours, theirs);
        let world = opened(&laid(&merge.record));
        let lid = world.entity_with_id(part(2));
        let name = lid.and_then(|lid| world.clone_component::<Name>(lid));
        assert!(
            name == Some(Name::new("shelf")) || is_told(&merge, 2),
            "the lid is {name:?}: {:?}",
            merge.conflicts
        );
    }
}

/// The crate's stamp, its lid's purse holding `coins`, among the others.
fn shelf_of(coins: i64) -> Shelf {
    let mut shelf = shelf();
    let filled = change(2, move |held: &mut MergePurse| held.coins = coins);
    shelf
        .0
        .insert(stamp("crate"), after(&a_crate(), &[&filled]));
    shelf
}

/// `scene` over the stamps of `shelf`, saved again after `added` more coins in the lid's purse.
fn paid(scene: &SceneRecord, shelf: &Shelf, added: i64) -> SceneRecord {
    let pay = change_piece(2, move |held: &mut MergePurse| held.coins += added);
    let laid = expand(scene, shelf).expect("the scene expands");
    collapse(&after(&laid, &[&pay]), shelf).expect("the scene collapses")
}

/// The coins in the lid's purse once `scene` is laid over the stamps of `shelf`.
fn coins_over(scene: &SceneRecord, shelf: &Shelf) -> i64 {
    let world = opened(&expand(scene, shelf).expect("the scene expands"));
    let purse = world.get::<MergePurse>(piece(&world, 2)).expect("a purse");
    purse.coins
}

/// Both add to the 15 the base holds; the stamp's 10 became more before one of them saved.
#[test]
fn coins_added_before_and_after_the_stamp_changed_add_up() {
    let old = shelf_of(10);
    let base = paid(&base(), &old, 5);
    let ours = paid(&base, &old, 3);
    let mut wrong = Vec::new();
    for stamped in [20, 40, 70, 100] {
        let new = shelf_of(stamped);
        let theirs = paid(&base, &new, 8);
        for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
            let merge = merged(&base, ours, theirs);
            assert_eq!(merge.conflicts, []);
            let coins = coins_over(&merge.record, &new);
            let expected = stamped + 5 + 3 + 8;
            if coins != expected {
                wrong.push((stamped, coins, expected));
            }
        }
    }
    assert_eq!(wrong, [], "the stamp's, what loads, what was expected");
}

/// The base's sheet says nothing of the coins: each side counts from the stamp it read.
#[test]
fn coins_first_added_before_and_after_the_stamp_changed_add_up_whoever_merges() {
    let (old, new) = (shelf_of(10), shelf_of(100));
    let ours = paid(&base(), &old, 3);
    let theirs = paid(&base(), &new, 8);
    let [here, there] = [
        merged(&base(), &ours, &theirs),
        merged(&base(), &theirs, &ours),
    ];
    assert_eq!([here.conflicts, there.conflicts], [[], []]);
    let coins = [&here.record, &there.record].map(|record| coins_over(record, &new));
    assert_eq!(coins, [111, 111], "the same, whoever merges");
}

/// A value a file may also hold as `money`.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct MergeTill {
    #[component(merge = "relative", formerly = "money")]
    coins: i64,
    label: String,
}

/// `scene` as an older build wrote it: the till's coins are its `money`.
fn before_the_rename(scene: &SceneRecord) -> SceneRecord {
    let mut scene = scene.clone();
    let mut columns = scene.imprints[0].sheet.traits.iter_mut();
    let column = columns.find(|column| column.path.to_string() == "coins");
    let column = column.expect("the coins were changed");
    column.path = LeafPath(vec![LeafStep::Field("money".to_owned())]);
    scene
}

/// The same 20 coins in both files, one of which calls the field `money`: they are not added twice.
#[test]
fn a_member_value_under_its_former_name_is_the_same_value() {
    let mut shelf = shelf();
    let till = give(
        2,
        MergeTill {
            coins: 10,
            label: String::new(),
        },
    );
    shelf.0.insert(stamp("crate"), after(&a_crate(), &[&till]));
    let save = |coins: i64| {
        let laid = expand(&base(), &shelf).expect("the scene expands");
        let put = change_piece(2, move |held: &mut MergeTill| held.coins = coins);
        collapse(&after(&laid, &[&put]), &shelf).expect("the scene collapses")
    };
    let coins = |scene: &SceneRecord| {
        let world = opened(&expand(scene, &shelf).expect("the scene expands"));
        world
            .get::<MergeTill>(piece(&world, 2))
            .expect("a till")
            .coins
    };
    let now = save(20);
    let former = before_the_rename(&now);
    assert_eq!(coins(&former), 20, "it reads");
    for (ours, theirs) in [(&now, &former), (&former, &now)] {
        let merge = merged(&base(), ours, theirs);
        assert_eq!(coins(&merge.record), 20, "{:?}", merge.conflicts);
    }
}

/// The lid stands as its own scene had it, whatever form the file gives its numbers.
#[test]
fn a_member_detached_with_its_changes_is_not_told_in_any_encoding() {
    let base = resaved(&base(), &[&weigh(2, 0.1)]);
    let detached = resaved(&base, &[&detach()]);
    let edited = resaved(&base, &[&rename_piece(4, "grip")]);
    let merge = merged(&base, &edited, &detached);
    let encodings: [&dyn SceneEncoding; 3] = [&CompactEncoding, &MsgPackEncoding, &TextEncoding];
    for encoding in encodings {
        let scene = through(encoding, &merge.record);
        let mut shelf = shelf();
        for file in shelf.0.values_mut() {
            *file = through(encoding, file);
        }
        let (_, said) = expand_reporting(&scene, &shelf).expect("it expands");
        let lid = said.iter().find(|entry| entry.entity == Some(part(2)));
        assert_eq!(
            lid,
            None,
            "{}: the lid is as its imprint has it",
            encoding.id()
        );
    }
}

/// The handle holds the crate up, and the crate is erased with it: its return is told.
#[test]
fn an_imprint_hung_from_its_own_member_comes_back_with_a_word() {
    let upside_down = [&hang_piece(4, None), &hang_piece_from(1, 4)];
    let base = resaved(&base(), &upside_down);
    let without = resaved(&base, &[&erase_piece(4)]);
    assert!(without.imprints.is_empty());
    let edited = resaved(&base, &[&rename_piece(2, "cover")]);
    for (ours, theirs, kind) in [
        (&without, &edited, ErasedByOurs),
        (&edited, &without, ErasedByTheirs),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.record.imprints.len(), 1, "theirs' cover is kept");
        assert_eq!(places(&merge.conflicts), [(id(ROOT), "", "", kind)]);
    }
}
