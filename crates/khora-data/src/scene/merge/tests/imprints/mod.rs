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

//! Imprints both sides of a merge edited, merged without their stamp and read back with it.

mod versions;

use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::merge::MergeRule;
use khora_core::script::ScriptValue;

use super::reading::{declare, guard, guarded, GUARD};
use super::*;
use crate::scene::record::{ReportEntry, ReportKind};
use crate::scene::{
    apply, collapse, expand, expand_reporting, lay_stamp, Identity, ImprintRecord, Sheet,
    StampSource,
};
use MergeConflictKind::{
    BothChanged, ErasedByOurs, ErasedByTheirs, Loop, TakenOffByOurs, TakenOffByTheirs,
};

/// The number of the imprint's root in the scenes here.
const ROOT: u64 = 20;

/// The stamps the scenes link to, by identity.
pub(super) struct Shelf(HashMap<AssetUUID, SceneRecord>);

impl StampSource for Shelf {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let file = self.0.get(&id).cloned();
        file.ok_or_else(|| format!("no file for {id}"))
    }
}

/// The identity of the stamp named `name`.
pub(super) fn stamp(name: &str) -> AssetUUID {
    AssetUUID::new_v5(name)
}

/// A crate: a lid with a hinge under it, and a handle beside.
pub(super) fn a_crate() -> SceneRecord {
    let named = |name| (Name::new(name), Transform::identity());
    let purse = |coins| MergePurse {
        coins,
        ..MergePurse::default()
    };
    level(|world| {
        declare(world, &["plate", "wear"]);
        let root = place(world, 1, named("crate"));
        let lid = place(
            world,
            2,
            (Name::new("lid"), Transform::identity(), purse(10)),
        );
        let hinge = place(world, 3, named("hinge"));
        let handle = place(world, 4, (Name::new("handle"), purse(1), Light::point()));
        guard(world, handle, &[("plate", 1), ("wear", 1)]);
        for (child, parent) in [(lid, root), (hinge, lid), (handle, root)] {
            assert!(world.set_parent(child, Some(parent)));
        }
    })
}

/// The stamps `crate`, and `barrel` and `chest`, which are crates under other names.
pub(super) fn shelf() -> Shelf {
    let renamed = |name| after(&a_crate(), &[&rename(1, name)]);
    Shelf(HashMap::from([
        (stamp("crate"), a_crate()),
        (stamp("barrel"), renamed("barrel")),
        (stamp("chest"), renamed("chest")),
    ]))
}

/// `scene` with an untouched imprint of `stamp`, its root `n`, at the end of its roots.
pub(super) fn with_imprint(mut scene: SceneRecord, n: u64, stamp: AssetUUID) -> SceneRecord {
    scene.entities.push(id(n));
    scene.imprints.push(ImprintRecord {
        root: id(n),
        stamp,
        sheet: Sheet::default(),
    });
    scene
}

/// A room, a yard under nothing, and an untouched crate.
fn base() -> SceneRecord {
    let scene = level(|world| {
        place(world, 10, (Name::new("room"), Transform::identity()));
        place(world, 11, (Name::new("yard"), Transform::identity()));
    });
    with_imprint(scene, ROOT, stamp("crate"))
}

/// The identity of what the stamp calls `n`, in the imprint.
fn part(n: u64) -> PersistentId {
    if n == 1 {
        id(ROOT)
    } else {
        PersistentId::within(id(ROOT), id(n))
    }
}

/// The entity the stamp calls `n`, in the imprint `world` holds.
#[track_caller]
fn piece(world: &World, n: u64) -> EntityId {
    let found = world.entity_with_id(part(n));
    found.unwrap_or_else(|| panic!("the imprint lost its {n}"))
}

/// `scene` with its imprints laid out, as a load reads it.
#[track_caller]
fn laid(scene: &SceneRecord) -> SceneRecord {
    match expand(scene, &shelf()) {
        Ok(expanded) => expanded,
        Err(failure) => panic!("the scene does not expand: {failure}"),
    }
}

/// `scene` once `edits` changed its world, saved again with its links.
fn resaved(scene: &SceneRecord, edits: &[&Edit]) -> SceneRecord {
    let edited = after(&laid(scene), edits);
    collapse(&edited, &shelf()).expect("the scene collapses")
}

/// An edit of the component `T` the piece `n` holds.
fn change_piece<T: Component>(n: u64, edit: impl Fn(&mut T) + 'static) -> Edit {
    Box::new(move |world| {
        let entity = piece(world, n);
        change_on(world, entity, &edit);
    })
}

/// An edit that names the piece `n` `name`.
fn rename_piece(n: u64, name: &'static str) -> Edit {
    change_piece(n, move |held: &mut Name| *held = Name::new(name))
}

/// An edit of the coins in the piece `n`'s purse.
fn coins(n: u64, coins: i64) -> Edit {
    change_piece(n, move |held: &mut MergePurse| held.coins = coins)
}

/// An edit of the `field` the script's component of the piece `n` holds.
fn guarding(n: u64, field: &'static str, value: i64) -> Edit {
    Box::new(move |world| {
        let entity = piece(world, n);
        let key = world.components().key_named(GUARD).expect("declared");
        let vtable = world.components().vtable(key).expect("declared");
        let layout = vtable.columns.packed().expect("a script's");
        let slot = layout.slot_of(field).expect("a field of it");
        let mut row = world.row_mut(entity, key).expect("it guards");
        let value = ScriptValue::Int(value);
        row.set_field(slot, &value).expect("the value fits");
    })
}

/// An edit that gives the piece `n`, which holds none, the component `value`.
fn give_piece<T: Component>(n: u64, value: T) -> Edit {
    Box::new(move |world| {
        let entity = piece(world, n);
        let given = world.add_component(entity, value.clone());
        given.expect("it had none");
    })
}

/// An edit that takes the component `T` off the piece `n`.
fn take_off_piece<T: Component>(n: u64) -> Edit {
    Box::new(move |world| {
        let entity = piece(world, n);
        world.remove_component::<T>(entity).expect("it held one");
    })
}

/// An edit that erases the piece `n`, the whole imprint for 1.
fn erase_piece(n: u64) -> Edit {
    Box::new(move |world| {
        let entity = piece(world, n);
        assert!(world.despawn_subtree(entity) > 0);
    })
}

/// An edit that hangs the piece `n` from the scene's `parent`, a root for `None`.
fn hang_piece(n: u64, parent: Option<u64>) -> Edit {
    Box::new(move |world| {
        let parent = parent.map(|parent| at(world, parent));
        let entity = piece(world, n);
        assert!(world.set_parent(entity, parent));
    })
}

/// An edit that hangs the scene's `n` from the piece `parent`.
fn hang_from_piece(n: u64, parent: u64) -> Edit {
    Box::new(move |world| {
        let (entity, parent) = (at(world, n), piece(world, parent));
        assert!(world.set_parent(entity, Some(parent)));
    })
}

/// Where conflicts are and of what kind; a name an imprint's stamp alone gives is not in the scene.
fn places(conflicts: &[MergeConflict]) -> Vec<(PersistentId, &str, &str, MergeConflictKind)> {
    conflicts
        .iter()
        .map(|conflict| {
            let component = conflict.component.as_deref().unwrap_or("");
            (
                conflict.entity,
                component,
                conflict.path.as_str(),
                conflict.kind,
            )
        })
        .collect()
}

/// Asserts two scenes open as the same world, and say the same of it.
#[track_caller]
fn assert_opens_as(scene: &SceneRecord, expected: &SceneRecord) {
    let [(scene, said), (expected, meant)] =
        [scene, expected].map(|scene| expand_reporting(scene, &shelf()).expect("it expands"));
    assert_same_world(&scene, &expected);
    assert_eq!(said, meant);
    opened(&scene);
}

/// Asserts two edits of `base` that do not meet are both in their merge, once laid out.
#[track_caller]
fn assert_both_laid(base: &SceneRecord, one: &Edit, other: &Edit) {
    let [ours, theirs] = [one, other].map(|edit| resaved(base, &[edit]));
    let both = resaved(base, &[one, other]);
    let [here, there] = [merged(base, &ours, &theirs), merged(base, &theirs, &ours)];
    for merge in [&here, &there] {
        assert_eq!(merge.conflicts, []);
        assert_opens_as(&merge.record, &both);
    }
    assert!(
        bytes(&here.record) == bytes(&there.record),
        "two files, by who merges"
    );
}

/// Asserts a merge both ways opens as the side merged into, and tells `place` alone.
#[track_caller]
fn assert_ours_laid(
    base: &SceneRecord,
    one: &SceneRecord,
    other: &SceneRecord,
    (entity, component, path): (PersistentId, &str, &str),
) {
    for (ours, theirs) in [(one, other), (other, one)] {
        let merge = merged(base, ours, theirs);
        assert_eq!(
            places(&merge.conflicts),
            [(entity, component, path, BothChanged)]
        );
        assert_opens_as(&merge.record, ours);
    }
}

/// Asserts what `kept` changed of what `without` erased or took off stands, whoever merges.
#[track_caller]
fn assert_change_stands(
    base: &SceneRecord,
    without: &SceneRecord,
    kept: &SceneRecord,
    (entity, component): (PersistentId, &str),
    [by_ours, by_theirs]: [MergeConflictKind; 2],
) {
    for (ours, theirs, kind) in [(without, kept, by_ours), (kept, without, by_theirs)] {
        let merge = merged(base, ours, theirs);
        assert_eq!(places(&merge.conflicts), [(entity, component, "", kind)]);
        assert_opens_as(&merge.record, kept);
    }
}

#[test]
fn an_imprint_both_edited_apart_keeps_both() {
    let base = base();
    let wide = || change_piece(2, |held: &mut Transform| held.scale.x = 2.0);
    let titled = change_piece(2, |held: &mut MergePurse| held.title = "lord".to_owned());
    let bright = change_piece(4, |held: &mut Light| held.enabled = false);
    let cup: Edit = Box::new(|world| {
        let lid = piece(world, 2);
        let cup = place(world, 30, Name::new("cup"));
        assert!(world.set_parent(cup, Some(lid)));
    });
    // Hung again, the lid comes after the handle.
    let lid_last: Edit = Box::new(|world| {
        let (root, lid) = (piece(world, 1), piece(world, 2));
        assert!(world.set_parent(lid, None));
        assert!(world.set_parent(lid, Some(root)));
    });
    assert_both_laid(&base, &rename_piece(2, "cover"), &wide());
    assert_both_laid(&base, &rename_piece(2, "cover"), &coins(4, 9));
    assert_both_laid(&base, &rename_piece(2, "cover"), &rename_piece(4, "grip"));
    assert_both_laid(&base, &coins(2, 3), &titled);
    let span = give_piece(2, MergeSpan::new(1.0, 2.0, ""));
    assert_both_laid(&base, &span, &take_off_piece::<Name>(3));
    assert_both_laid(&base, &span, &wide());
    assert_both_laid(&base, &erase_piece(3), &rename_piece(4, "grip"));
    assert_both_laid(&base, &cup, &bright);
    assert_both_laid(&base, &cup, &rename_piece(2, "cover"));
    assert_both_laid(&base, &lid_last, &rename_piece(2, "cover"));
    assert_both_laid(&base, &hang_piece(1, Some(10)), &rename_piece(2, "cover"));
    assert_both_laid(&base, &rename(10, "hall"), &rename_piece(2, "cover"));
    assert_both_laid(&base, &hang_from_piece(11, 2), &rename_piece(2, "cover"));
}

/// The stamp's own value never moved: the merged imprint opens on it with nothing to say.
#[test]
fn two_changes_of_a_members_counter_add_up() {
    let untouched = base();
    let base = resaved(&untouched, &[&coins(2, 15)]);
    for (base, expected) in [(&untouched, 27), (&base, 22)] {
        let [ours, theirs] = [20, 17].map(|now| resaved(base, &[&coins(2, now)]));
        for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
            let merge = merged(base, ours, theirs);
            assert_eq!(merge.conflicts, []);
            let expected = resaved(base, &[&coins(2, expected)]);
            assert_opens_as(&merge.record, &expected);
        }
    }
}

/// A sheet written without what the stamp held has nothing to add to.
#[test]
fn a_members_counter_with_no_former_value_is_a_conflict() {
    let base = base();
    let [ours, theirs] = [20, 17].map(|now| {
        let mut scene = resaved(&base, &[&coins(2, now)]);
        for column in &mut scene.imprints[0].sheet.traits {
            column.was.clear();
        }
        scene
    });
    assert_ours_laid(&base, &ours, &theirs, (part(2), "MergePurse", "coins"));
}

#[test]
fn the_same_member_value_is_a_conflict() {
    let base = base();
    let [ours, theirs] = ["cover", "top"].map(|name| resaved(&base, &[&rename_piece(2, name)]));
    assert_ours_laid(&base, &ours, &theirs, (part(2), "Name", ""));

    let same = resaved(&base, &[&rename_piece(2, "cover"), &rename(10, "hall")]);
    let merge = merged(&base, &ours, &same);
    assert_eq!(merge.conflicts, [], "the same name twice");
    assert_opens_as(&merge.record, &same);
}

/// No trait left is a change as another: the author gave the stamp's value back.
#[test]
fn a_value_given_back_to_the_stamp_is_a_change() {
    let base = resaved(&base(), &[&rename_piece(2, "cover")]);
    let given_back = rename_piece(2, "lid");
    assert_both_laid(&base, &given_back, &rename_piece(4, "grip"));

    let back = resaved(&base, &[&given_back]);
    let other = resaved(&base, &[&rename_piece(2, "top")]);
    assert_ours_laid(&base, &back, &other, (part(2), "Name", ""));
}

#[test]
fn a_member_value_inside_a_place_the_other_changed_whole() {
    let base = base();
    let sun = resaved(
        &base,
        &[&change_piece(4, |held: &mut Light| {
            *held = Light::spot();
        })],
    );
    let wide = resaved(
        &base,
        &[&change_piece(4, |held: &mut Light| {
            if let khora_core::renderer::light::LightType::Point(point) = &mut held.light_type {
                point.range = 42.0;
            }
        })],
    );
    assert_ours_laid(&base, &sun, &wide, (part(4), "Light", "light_type"));
}

#[test]
fn a_script_component_of_a_member_merges_by_its_fields() {
    let base = base();
    assert_both_laid(&base, &guarding(4, "plate", 9), &guarding(4, "wear", 5));

    let [ours, theirs] = [9, 5].map(|value| resaved(&base, &[&guarding(4, "plate", value)]));
    let merge = merged(&base, &ours, &theirs);
    assert_eq!(
        places(&merge.conflicts),
        [(part(4), GUARD, "plate", BothChanged)]
    );
    let world = opened(&laid(&merge.record));
    let plate = guarded(&world, piece(&world, 4), "plate");
    assert_eq!(plate, ScriptValue::Int(9));
}

#[test]
fn a_member_merges_by_the_rule_its_script_declares() {
    let mut ruled = a_crate();
    for field in &mut ruled.declared[0].fields {
        field.merge = Some(MergeRule::Relative);
    }
    let shelf = Shelf(HashMap::from([(stamp("crate"), ruled)]));
    let base = base();
    let laid = |scene: &SceneRecord| expand(scene, &shelf).expect("the scene expands");
    let [ours, theirs] = [9, 5].map(|value| {
        let edited = after(&laid(&base), &[&guarding(4, "plate", value)]);
        collapse(&edited, &shelf).expect("the scene collapses")
    });
    let merge = merged(&base, &ours, &theirs);
    assert_eq!(merge.conflicts, []);
    let world = opened(&laid(&merge.record));
    let plate = guarded(&world, piece(&world, 4), "plate");
    assert_eq!(plate, ScriptValue::Int(1 + 8 + 4));
}

/// The scene gave the component, not the stamp: it merges by its values all the same.
#[test]
fn a_component_given_to_a_member_before_both_edits_merges_by_its_fields() {
    let base = resaved(&base(), &[&give_piece(3, MergeSpan::new(1.0, 2.0, ""))]);
    let longer = change_piece(3, |held: &mut MergeSpan| held.greatest = 5.0);
    let named = change_piece(3, |held: &mut MergeSpan| held.label = "gap".to_owned());
    assert_both_laid(&base, &longer, &named);
}

#[test]
fn a_component_of_a_member_taken_off_here_and_changed_there_is_kept() {
    let base = base();
    let without = resaved(&base, &[&take_off_piece::<MergePurse>(2)]);
    let changed = resaved(&base, &[&coins(2, 3)]);
    assert_change_stands(
        &base,
        &without,
        &changed,
        (part(2), "MergePurse"),
        [TakenOffByOurs, TakenOffByTheirs],
    );
}

#[test]
fn a_component_both_give_a_member_is_ours() {
    let base = base();
    let [ours, theirs] =
        [2.0, 3.0].map(|end| resaved(&base, &[&give_piece(3, MergeSpan::new(1.0, end, ""))]));
    assert_ours_laid(&base, &ours, &theirs, (part(3), "MergeSpan", ""));
}

#[test]
fn two_stamps_for_one_imprint_keep_ours() {
    let linked = |name, piece: &Edit| {
        let mut scene = resaved(&base(), &[piece]);
        scene.imprints[0].stamp = stamp(name);
        scene
    };
    let ours = linked("barrel", &rename_piece(2, "cover"));
    let theirs = linked("chest", &rename_piece(4, "grip"));
    assert_ours_laid(&base(), &ours, &theirs, (id(ROOT), "Imprint", ""));
}

/// The link is the one changed, and what the other wrote on the imprint is there or told.
#[test]
fn a_stamp_one_side_changed_is_the_link() {
    let base = base();
    let mut linked = base.clone();
    linked.imprints[0].stamp = stamp("barrel");
    let merge = merged(&base, &linked, &resaved(&base, &[&rename(10, "hall")]));
    assert_eq!(merge.conflicts, []);
    assert_eq!(merge.record.imprints, linked.imprints);

    let edited = resaved(&base, &[&rename_piece(2, "cover")]);
    for (ours, theirs) in [(&linked, &edited), (&edited, &linked)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.record.imprints[0].stamp, stamp("barrel"));
        let world = opened(&laid(&merge.record));
        let name = world.get::<Name>(piece(&world, 2)).expect("named").as_str();
        let told = merge.conflicts.iter();
        let mut told = told.filter(|one| [part(1), part(2)].contains(&one.entity));
        assert!(
            name == "cover" || told.next().is_some(),
            "the new name is lost without a word: {:?}",
            merge.conflicts
        );
    }
}

#[test]
fn an_imprint_erased_here_and_edited_there_is_kept() {
    let base = base();
    let without = resaved(&base, &[&erase_piece(1)]);
    assert!(without.imprints.is_empty());
    let by = [ErasedByOurs, ErasedByTheirs];
    for edit in [
        rename_piece(2, "cover"),
        erase_piece(4),
        give_piece(3, MergeSpan::new(1.0, 2.0, "")),
        hang_piece(1, Some(10)),
        hang_from_piece(11, 1),
    ] {
        let edited = resaved(&base, &[&edit]);
        assert_change_stands(&base, &without, &edited, (id(ROOT), ""), by);
    }

    // Left alone by the other, it is gone.
    assert_both_laid(&base, &erase_piece(1), &rename(10, "hall"));
}

/// The imprint went with the room it stood in: it comes back with it, edited.
#[test]
fn an_imprint_erased_with_its_room_and_edited_is_kept_with_it() {
    let base = resaved(&base(), &[&hang_piece(1, Some(10))]);
    let without = resaved(&base, &[&erase(10)]);
    assert!(without.imprints.is_empty());
    let edited = resaved(&base, &[&rename_piece(2, "cover")]);
    let by = [ErasedByOurs, ErasedByTheirs];
    assert_change_stands(&base, &without, &edited, (id(10), ""), by);
}

#[test]
fn a_member_erased_here_and_edited_there_is_kept() {
    let base = base();
    let by = [ErasedByOurs, ErasedByTheirs];
    let without = resaved(&base, &[&erase_piece(4)]);
    for edit in [
        rename_piece(4, "grip"),
        coins(4, 9),
        take_off_piece::<Light>(4),
        give_piece(4, MergeSpan::new(1.0, 2.0, "")),
    ] {
        let edited = resaved(&base, &[&edit]);
        assert_change_stands(&base, &without, &edited, (part(4), ""), by);
    }
}

/// The hinge goes with its lid once laid out: the change made to it is told, never dropped in silence.
#[test]
fn a_change_deep_in_an_erased_member_is_told() {
    let base = base();
    let without = resaved(&base, &[&erase_piece(2)]);
    let edited = resaved(&base, &[&rename_piece(3, "pin")]);
    for (ours, theirs, kind) in [
        (&without, &edited, ErasedByOurs),
        (&edited, &without, ErasedByTheirs),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(places(&merge.conflicts), [(part(3), "", "", kind)]);
        let (expanded, said) = expand_reporting(&merge.record, &shelf()).expect("it expands");
        let world = opened(&expanded);
        let kept = world.entity_with_id(part(3));
        let kept = kept.and_then(|hinge| world.clone_component::<Name>(hinge));
        let told = said.iter().any(|entry| entry.entity == Some(part(3)));
        assert!(kept == Some(Name::new("pin")) || told, "{said:?}");
    }
}

/// An imprint's root stands in the scene as another entity, though its parent is in its sheet.
#[test]
fn a_loop_through_an_imprints_root_keeps_ours() {
    let base = base();
    let under = resaved(&base, &[&hang_from_piece(10, 1)]);
    let over = resaved(&base, &[&hang_piece(1, Some(10))]);
    for (ours, theirs, back) in [(&under, &over, id(ROOT)), (&over, &under, id(10))] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(places(&merge.conflicts), [(back, "Parent", "", Loop)]);
        assert_opens_as(&merge.record, ours);
    }
}

/// The scene does not say whose lid it is: the load, which has the stamp, opens the loop and says it.
#[test]
fn a_loop_through_an_imprints_member_is_undone_by_the_load() {
    let base = base();
    let under = resaved(&base, &[&hang_from_piece(10, 2)]);
    let over = resaved(&base, &[&hang_piece(1, Some(10))]);
    for (ours, theirs) in [(&under, &over), (&over, &under)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        let (expanded, said) = expand_reporting(&merge.record, &shelf()).expect("it expands");
        let undone = ReportEntry {
            entity: Some(id(ROOT)),
            component: Some("Parent".to_owned()),
            path: String::new(),
            kind: ReportKind::MergeRefused,
        };
        assert_eq!(said, [undone]);
        let world = opened(&expanded);
        let parent = |entity| world.get::<Parent>(entity).map(|parent| parent.0);
        assert_eq!(parent(at(&world, 10)), Some(piece(&world, 2)));
        assert_eq!(parent(piece(&world, 1)), None);
    }
}

/// The merge cannot tell whose member its parent is: the load makes it a root, and says it.
#[test]
fn what_hangs_from_a_member_of_an_erased_imprint_is_a_root() {
    let base = base();
    let without = resaved(&base, &[&erase_piece(1)]);
    let hung = resaved(&base, &[&hang_from_piece(10, 2)]);
    for (ours, theirs) in [(&without, &hung), (&hung, &without)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert!(merge.record.imprints.is_empty());
        let mut world = World::new();
        let applied = apply(&mut world, &laid(&merge.record), Identity::Keep).expect("it loads");
        let dead =
            applied.report.entries.iter().any(|entry| {
                entry.entity == Some(id(10)) && entry.kind == ReportKind::DeadReference
            });
        assert!(dead, "{:?}", applied.report);
        let room = at(&world, 10);
        let parent = world.get::<Parent>(room).map(|parent| parent.0);
        assert!(parent.is_none_or(|parent| !world.contains(parent)));
    }
}

/// As the load of the scene is: its sheet cannot be read either.
#[test]
fn an_unknown_component_in_an_imprint_refuses_the_merge() {
    let base = base();
    let ours = resaved(&base, &[&rename(10, "hall")]);
    let mut theirs = resaved(&base, &[&rename_piece(2, "cover")]);
    theirs.imprints[0].sheet.traits[0].component = "MergeNobody".to_owned();
    assert!(expand(&theirs, &shelf()).is_err(), "the scene opens");
    for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
        let failure = merge_scenes(&base, ours, theirs).expect_err("nothing reads it");
        assert!(failure.message.contains("MergeNobody"), "{failure}");
    }
}

/// A stamp is laid from its first entity: a merge leaves its root there, imprints inside it or not.
#[test]
fn a_stamp_file_keeps_its_root_first() {
    let start = with_imprint(
        level(|world| {
            let root = place(world, 1, (Name::new("cart"), Transform::identity()));
            let wheel = place(world, 2, (Name::new("wheel"), Transform::identity()));
            assert!(world.set_parent(wheel, Some(root)));
        }),
        ROOT,
        stamp("crate"),
    );
    let base = resaved(&start, &[&hang_piece(1, Some(1))]);
    assert_eq!(base.entities[0], id(1));
    let ours = resaved(&base, &[&rename(1, "wagon"), &make(8, "seat", Some(1))]);
    // The wheel hangs from the crate, whose place the scene holds in its sheet alone.
    let moved = hang_from_piece(2, 1);
    let theirs = resaved(&base, &[&moved, &make(9, "flag", Some(1))]);
    for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_eq!(merge.record.entities[0], id(1));

        let mut shelf = shelf();
        let cart = stamp("cart");
        shelf.0.insert(cart, merge.record);
        let mut world = World::new();
        let root = lay_stamp(&mut world, cart, &shelf).expect("the stamp is laid");
        assert_eq!(world.get::<Name>(root).map(Name::as_str), Some("wagon"));
        // The cart, the wheel, the seat, the flag and the crate's four.
        assert_eq!(world.iter_entities().count(), 8);
    }
}
