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

//! How the three versions are read before they are merged: names, scripts, and no base at all.

use khora_core::merge::MergeRule;
use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};
use crate::scene::declared::DeclaredFieldRecord;
use crate::scene::record::{Record, VariantPayload};
use crate::scene::{apply, Identity, MsgPackEncoding, TextEncoding};
use khora_macros::Component;
use MergeConflictKind::{BothChanged, Unfit};

/// The component a script declares here, its fields all `int`s that start at 0.
pub(super) const GUARD: &str = "MergeGuard";

/// Declares the script's component in `world` with `fields`, all `int`s that start at 0.
pub(super) fn declare(world: &mut World, fields: &[&str]) {
    let fields: Vec<_> = fields
        .iter()
        .map(|name| (*name, ScriptValue::Int(0)))
        .collect();
    declare_as(world, &fields);
}

/// Declares the script's component in `world` with `fields`, each of its default's type.
fn declare_as(world: &mut World, fields: &[(&str, ScriptValue)]) {
    let field = |(name, default): &(&str, ScriptValue)| PackedField {
        name: (*name).to_owned(),
        kind: match default {
            ScriptValue::Int(_) => FieldKind::Int,
            ScriptValue::Float(_) => FieldKind::Float,
            other => panic!("no field here holds {other:?}"),
        },
        default: default.clone(),
    };
    let layout = PackedLayout::new(fields.iter().map(field).collect()).expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: GUARD.to_owned(),
            domain: SemanticDomain::Physics,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("the name is free");
}

/// Gives `entity` the script's component, holding `values`.
pub(super) fn guard(world: &mut World, entity: EntityId, values: &[(&str, i64)]) {
    let key = world.components().key_named(GUARD).expect("declared");
    let values = values
        .iter()
        .map(|(field, value)| ((*field).to_owned(), ScriptValue::Int(*value)))
        .collect();
    world
        .add_runtime_component(entity, key, &ScriptValue::Struct(values))
        .expect("the values fit");
}

/// The value `entity` holds in the script's `field`.
#[track_caller]
pub(super) fn guarded(world: &World, entity: EntityId, field: &str) -> ScriptValue {
    let key = world.components().key_named(GUARD).expect("declared");
    let vtable = world.components().vtable(key).expect("declared");
    let layout = vtable.columns.packed().expect("a script's");
    let slot = layout.slot_of(field).expect("a field of it");
    let row = world.row(entity, key).expect("it guards");
    row.field(slot).expect("a field of it")
}

/// A guard, 1, whose script's component is declared with `fields` and holds `values`, and a ward, 2.
fn scripted(fields: &[&str], values: &[(&str, i64)]) -> SceneRecord {
    level(|world| {
        declare(world, fields);
        let entity = place(world, 1, Name::new("guard"));
        guard(world, entity, values);
        place(world, 2, Name::new("ward"));
    })
}

/// The values of the guard's component in `record`, in the order of `fields`.
#[track_caller]
fn values(record: &SceneRecord, fields: &[&str]) -> Vec<ScriptValue> {
    let world = opened(record);
    let entity = at(&world, 1);
    let of = |field: &&str| guarded(&world, entity, field);
    fields.iter().map(of).collect()
}

#[test]
fn a_script_component_merges_by_its_fields() {
    let fields = ["plate", "wear"];
    let of = |plate, wear| scripted(&fields, &[("plate", plate), ("wear", wear)]);
    let (base, one, other) = (of(1, 1), of(9, 1), of(1, 5));
    for (ours, theirs) in [(&one, &other), (&other, &one)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &of(9, 5));
    }

    let merge = merged(&base, &of(5, 5), &of(9, 1));
    assert_same_world(&merge.record, &of(5, 5));
    assert_eq!(
        merge.conflicts,
        [conflict(1, "guard", GUARD, "plate", BothChanged)]
    );
}

/// The side whose script changed says what the component is, and the other's values are read by it.
#[test]
fn a_declaration_one_side_changed_is_the_merged_one() {
    let before = ["plate"];
    let now = ["plate", "wear"];
    let base = scripted(&before, &[("plate", 1)]);
    let relaid = scripted(&now, &[("plate", 1), ("wear", 7)]);
    let edited = scripted(&before, &[("plate", 9)]);
    for (ours, theirs) in [(&relaid, &edited), (&edited, &relaid)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_eq!(merge.record.declared, relaid.declared);
        let expected = [9, 7].map(ScriptValue::Int);
        assert_eq!(values(&merge.record, &now), expected);
    }
}

/// Git merges the two lines added to the script: the scene has both fields.
#[test]
fn a_field_each_side_declared_is_there_with_its_values() {
    let base = scripted(&["plate"], &[("plate", 1)]);
    let one = scripted(&["plate", "wear"], &[("plate", 1), ("wear", 7)]);
    let other = scripted(&["plate", "gems"], &[("plate", 9), ("gems", 5)]);
    let [here, there] = [merged(&base, &one, &other), merged(&base, &other, &one)];
    for merge in [&here, &there] {
        assert_eq!(merge.conflicts, []);
        assert_eq!(declared(&merge.record), ["gems", "plate", "wear"]);
        let expected = [9, 7, 5].map(ScriptValue::Int);
        assert_eq!(values(&merge.record, &["plate", "wear", "gems"]), expected);
    }
    assert!(
        bytes(&here.record) == bytes(&there.record),
        "two files, by who merges"
    );
}

/// The names of the fields `record` declares the script's component with, sorted.
#[track_caller]
fn declared(record: &SceneRecord) -> Vec<&str> {
    let [declared] = record.declared.as_slice() else {
        panic!("one declaration, not {:?}", record.declared);
    };
    let mut fields: Vec<_> = declared.fields.iter().map(|field| &*field.name).collect();
    fields.sort_unstable();
    fields
}

/// A ward, 1, and two guards, 2 and 3, the script's component declared with `fields` and holding them.
fn patrol(fields: &[(&str, ScriptValue)]) -> SceneRecord {
    level(|world| {
        declare_as(world, fields);
        place(world, 1, Name::new("ward"));
        for (n, name) in [(2, "guard"), (3, "sentry")] {
            let entity = place(world, n, Name::new(name));
            guard(world, entity, &[]);
        }
    })
}

/// One field cannot be of two types: ours, told once, where an author finds the component first.
#[test]
fn a_field_both_sides_declared_apart_is_ours() {
    let plate = || ("plate", ScriptValue::Int(1));
    let base = patrol(&[plate()]);
    let whole = patrol(&[plate(), ("wear", ScriptValue::Int(7))]);
    let real = patrol(&[plate(), ("wear", ScriptValue::Float(0.5))]);
    for (ours, theirs) in [(&whole, &real), (&real, &whole)] {
        let theirs = after(theirs, &[&rename(3, "scout")]);
        let merge = merged(&base, ours, &theirs);
        assert_eq!(
            merge.conflicts,
            [conflict(2, "guard", GUARD, "wear", BothChanged)]
        );
        assert_same_world(&merge.record, &after(ours, &[&rename(3, "scout")]));
    }
}

#[test]
fn a_field_one_side_took_off_is_gone() {
    let base = scripted(&["plate", "wear"], &[("plate", 1), ("wear", 7)]);
    let without = scripted(&["plate"], &[("plate", 1)]);
    let edited = scripted(&["plate", "wear"], &[("plate", 9), ("wear", 7)]);
    for (ours, theirs) in [(&without, &edited), (&edited, &without)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &scripted(&["plate"], &[("plate", 9)]));
    }
}

/// Taken off by one side and given another type by the other: it is there, as that one declares it.
#[test]
fn a_field_taken_off_here_and_declared_otherwise_there_is_kept() {
    let plate = || ("plate", ScriptValue::Int(1));
    let base = patrol(&[plate(), ("wear", ScriptValue::Int(7))]);
    let without = patrol(&[plate()]);
    let real = patrol(&[plate(), ("wear", ScriptValue::Float(0.5))]);
    for (ours, theirs) in [(&without, &real), (&real, &without)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(
            merge.conflicts,
            [conflict(2, "guard", GUARD, "wear", BothChanged)]
        );
        assert_same_world(&merge.record, &real);
    }
}

/// `record` with its component `from` named `to`, as a file of another build holds it.
fn named_otherwise(record: &SceneRecord, from: &str, to: &str) -> SceneRecord {
    let mut record = record.clone();
    let names = record
        .pages
        .iter_mut()
        .flat_map(|page| &mut page.components);
    let mut found = names.filter(|name| *name == from).peekable();
    assert!(found.peek().is_some(), "no page holds `{from}`");
    found.for_each(|name| *name = to.to_owned());
    record
}

/// A guard and a ward, each with a purse.
fn pursed() -> SceneRecord {
    level(|world| {
        place(world, 1, (Name::new("guard"), MergePurse::default()));
        place(world, 2, (Name::new("ward"), MergePurse::default()));
    })
}

/// A version an older build wrote is no change: the names are today's before anything is compared.
#[test]
fn a_version_written_under_a_former_name_is_no_change() {
    let base = pursed();
    let rich = change(1, |held: &mut MergePurse| held.coins = 9);
    let titled = change(1, |held: &mut MergePurse| held.title = "lord".to_owned());
    let [ours, theirs] = [&rich, &titled].map(|edit| after(&base, &[edit]));
    let both = after(&base, &[&rich, &titled]);
    let old = |record| named_otherwise(record, "MergePurse", "MergeOldPurse");
    for [base, ours, theirs] in [
        [old(&base), ours.clone(), theirs.clone()],
        [base.clone(), old(&ours), theirs.clone()],
        [base.clone(), ours.clone(), old(&theirs)],
        [old(&base), old(&ours), theirs.clone()],
    ] {
        let merge = merged(&base, &ours, &theirs);
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &both);
    }
}

/// Dropped, it would be lost from the merged file: whichever version holds it.
#[test]
fn an_unknown_component_refuses_the_merge() {
    let base = pursed();
    let ours = after(&base, &[&rename(1, "captain")]);
    let theirs = after(&base, &[&rename(2, "prisoner")]);
    let strange = |record| named_otherwise(record, "MergePurse", "MergeNobody");
    for versions in [
        [strange(&base), ours.clone(), theirs.clone()],
        [base.clone(), strange(&ours), theirs.clone()],
        [base.clone(), ours.clone(), strange(&theirs)],
        // Even where a side that changed nothing could be passed over.
        [base.clone(), base.clone(), strange(&theirs)],
    ] {
        let [base, ours, theirs] = &versions;
        let failure = merge_scenes(base, ours, theirs).expect_err("nothing reads it");
        assert!(failure.message.contains("MergeNobody"), "{failure}");
    }
}

/// With no version to compare with, what both hold alike stands, and the rest is ours.
#[test]
fn without_a_common_ancestor_what_differs_is_ours_and_told() {
    let nothing = SceneRecord::default();
    let start = pursed();
    let ours = after(
        &start,
        &[
            &change(1, |held: &mut MergePurse| held.coins = 9),
            &make(8, "well", None),
        ],
    );
    let theirs = after(
        &start,
        &[
            &change(1, |held: &mut MergePurse| held.level = 4),
            &give(2, Transform::identity()),
            &make(9, "gate", None),
        ],
    );
    let merge = merged(&nothing, &ours, &theirs);
    assert_eq!(
        merge.conflicts,
        [conflict(1, "guard", "MergePurse", "", BothChanged)]
    );
    assert_eq!(merge.record.entities.len(), 4);
    let of = |n| held::<MergePurse>(&merge.record, n);
    assert_eq!(of(1), held(&ours, 1), "whole, not the two added up");
    assert_eq!(of(2), held(&start, 2));
    assert_eq!(held(&merge.record, 2), Some(Transform::identity()));
    assert_eq!(held(&merge.record, 8), Some(Name::new("well")));
    assert_eq!(held(&merge.record, 9), Some(Name::new("gate")));
}

/// Ours gave a value the other's new type has no form for: read as its default, it is lost.
#[test]
fn a_value_the_other_sides_new_type_refuses_is_told() {
    let base = patrol(&[("plate", ScriptValue::Float(0.5))]);
    let whole = patrol(&[("plate", ScriptValue::Int(3))]);
    let edited = after(
        &base,
        &[&(Box::new(|world: &mut World| {
            let entity = at(world, 2);
            let key = world.components().key_named(GUARD).expect("declared");
            let vtable = world.components().vtable(key).expect("declared");
            let layout = vtable.columns.packed().expect("a script's");
            let slot = layout.slot_of("plate").expect("a field of it");
            let mut row = world.row_mut(entity, key).expect("it guards");
            let value = ScriptValue::Float(0.75);
            row.set_field(slot, &value).expect("the value fits");
        }) as Edit)],
    );
    for (ours, theirs) in [(&edited, &whole), (&whole, &edited)] {
        let merge = merged(&base, ours, theirs);
        let mut world = World::new();
        let loaded = apply(&mut world, &merge.record, Identity::Keep).expect("it loads");
        let plate = guarded(&world, at(&world, 2), "plate");
        let is_told = merge.conflicts.iter().any(|one| one.entity == id(2))
            || (loaded.report.entries.iter()).any(|entry| entry.entity == Some(id(2)));
        assert!(
            plate == ScriptValue::Float(0.75) || is_told,
            "0.75 became {plate:?} without a word"
        );
    }
}

/// Both scenes gained the component, one of them saying a game save keeps it.
#[test]
fn a_component_one_side_calls_resumable_merges_the_same_whoever_merges() {
    let nothing = SceneRecord::default();
    let plain = patrol(&[("plate", ScriptValue::Int(1))]);
    let mut resumable = plain.clone();
    resumable.declared[0].resumable = true;
    let here = merged(&nothing, &plain, &resumable);
    let there = merged(&nothing, &resumable, &plain);
    assert!(
        !here.conflicts.is_empty() || bytes(&here.record) == bytes(&there.record),
        "two files, by who merges, and no conflict"
    );
}

/// A file read from text holds a component as a map, where a world gives a struct.
#[test]
fn a_field_both_sides_declared_apart_is_ours_in_every_encoding() {
    let plate = || ("plate", ScriptValue::Int(1));
    let base = patrol(&[plate()]);
    let whole = patrol(&[plate(), ("wear", ScriptValue::Int(7))]);
    let real = patrol(&[plate(), ("wear", ScriptValue::Float(0.5))]);
    let encodings: [&dyn SceneEncoding; 3] = [&CompactEncoding, &MsgPackEncoding, &TextEncoding];
    for encoding in encodings {
        let read = |scene: &SceneRecord| {
            let bytes = encoding.encode(scene).expect("the scene encodes");
            encoding.decode(&bytes).expect("the scene decodes")
        };
        for (ours, theirs) in [(&real, &whole), (&whole, &real)] {
            let merge = merged(&read(&base), &read(ours), &read(theirs));
            assert_same_world(&merge.record, ours);
            let told = [conflict(2, "guard", GUARD, "wear", BothChanged)];
            assert_eq!(merge.conflicts, told, "{}", encoding.id());
        }
    }
}

/// `record` with a field `horns` in the creature's form, which its type had once.
fn horned(record: &SceneRecord) -> SceneRecord {
    let mut record = record.clone();
    let cells = record.pages.iter_mut().flat_map(|page| {
        let columns = page.components.iter().zip(&mut page.columns);
        let columns = columns.filter(|(name, _)| *name == "MergeCreature");
        columns.flat_map(|(_, column)| column)
    });
    let mut found = 0;
    for cell in cells {
        let Record::Struct { fields, .. } = &mut **cell else {
            panic!("a struct, not {cell:?}");
        };
        let form = fields.iter_mut().find(|(name, _)| name == "form");
        let Some((
            _,
            Record::Variant {
                payload: VariantPayload::Struct(held),
                ..
            },
        )) = form
        else {
            panic!("a beast");
        };
        held.push(("horns".to_owned(), Record::I64(2)));
        found += 1;
    }
    assert_eq!(found, 1, "one creature");
    record
}

/// Every version was written before the type lost `horns`: no side changed them.
#[test]
fn a_value_no_type_has_a_place_for_and_no_side_changed_is_not_told() {
    let beast = |claws| MergeCreature {
        form: MergeForm::Beast { claws, fur: 1 },
        age: 3,
    };
    let base = level(|world| {
        place(world, 1, (Name::new("wolf"), beast(4)));
        place(world, 2, Name::new("ward"));
    });
    let clawed = change(1, move |held: &mut MergeCreature| *held = beast(9));
    let (ours, theirs) = (after(&base, &[&clawed]), after(&base, &[&rename(2, "den")]));
    let merge = merged(&horned(&base), &horned(&ours), &horned(&theirs));
    assert_eq!(merge.conflicts, []);
    assert_same_world(&merge.record, &after(&ours, &[&rename(2, "den")]));
}

/// Values in a list, in a component a file may also call `MergeOldHerd`.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Physics, formerly = "MergeOldHerd")]
struct MergeHerd {
    beasts: Vec<MergeForm>,
}

/// A herd of one, 1, that also holds `horns`, which its type had once.
fn herd(horns: i64) -> SceneRecord {
    let beasts = vec![MergeForm::Beast { claws: 1, fur: 1 }];
    let mut record = level(|world| {
        place(world, 1, (Name::new("herd"), MergeHerd { beasts }));
    });
    let cell = record.pages.iter_mut().find_map(|page| {
        let at = page
            .components
            .iter()
            .position(|name| name == "MergeHerd")?;
        page.columns[at].first_mut()
    });
    let Some(Record::Struct { fields, .. }) = cell.map(|cell| &mut **cell) else {
        panic!("no herd");
    };
    let Record::Seq(beasts) = &mut fields[0].1 else {
        panic!("a list");
    };
    let Record::Variant {
        payload: VariantPayload::Struct(held),
        ..
    } = &mut beasts[0]
    else {
        panic!("a beast");
    };
    held.push(("horns".to_owned(), Record::I64(horns)));
    record
}

/// Ours changed `horns`, and the merge drops them: wherever they were, an author is told.
#[test]
fn a_value_lost_in_a_list_or_under_a_former_name_is_told() {
    let old = |record| named_otherwise(&record, "MergeHerd", "MergeOldHerd");
    for [base, ours] in [[herd(1), herd(5)], [old(herd(1)), old(herd(5))]] {
        for (ours, theirs) in [(&ours, &base), (&base, &ours)] {
            let merge = merged(&base, ours, theirs);
            let mut told = merge.conflicts.iter().map(|one| (one.entity, one.kind));
            let is_told = told.any(|one| one == (id(1), Unfit));
            assert!(is_told, "5 horns are lost: {:?}", merge.conflicts);
        }
    }
}

/// Two guards, 1 and 2, whose script gives their gold the merge rule `rule`, holding `gold`.
fn paid(rule: Option<MergeRule>, gold: [i64; 2]) -> SceneRecord {
    level(|world| {
        let field = PackedField {
            name: "gold".to_owned(),
            kind: FieldKind::Int,
            default: ScriptValue::Int(0),
        };
        let layout = PackedLayout::new(vec![field]).expect("a valid layout");
        world
            .register_runtime_component(RuntimeComponentDecl {
                name: GUARD.to_owned(),
                domain: SemanticDomain::Physics,
                provenance: ComponentProvenance::Authored,
                resumable: false,
                layout: layout.with_merges(vec![rule]),
            })
            .expect("the name is free");
        for (n, gold) in [1, 2].into_iter().zip(gold) {
            let entity = place(world, n, Name::new("guard"));
            guard(world, entity, &[("gold", gold)]);
        }
    })
}

/// The rule alone is declared apart, the field is of one type: what each side wrote in it stays.
#[test]
fn a_field_given_two_merge_rules_keeps_the_values_of_both_sides() {
    let base = paid(None, [100, 100]);
    let one = paid(Some(MergeRule::Relative), [130, 100]);
    let other = paid(Some(MergeRule::Highest), [100, 170]);
    for (ours, theirs) in [(&one, &other), (&other, &one)] {
        let merge = merged(&base, ours, theirs);
        let world = opened(&merge.record);
        let gold = [1, 2].map(|n| guarded(&world, at(&world, n), "gold"));
        assert_eq!(
            gold,
            [130, 170].map(ScriptValue::Int),
            "{:?}",
            merge.conflicts
        );
    }
}

/// Returns the merge rule `record` declares the guards' gold with.
#[track_caller]
fn rule_of(record: &SceneRecord) -> Option<MergeRule> {
    let [declared] = record.declared.as_slice() else {
        panic!("one declaration, not {:?}", record.declared);
    };
    let gold = declared.field("gold").expect("the gold is declared");
    gold.merge
}

#[test]
fn a_merge_rule_is_kept_from_the_side_that_gave_it_else_ours() {
    let base = paid(None, [100, 100]);
    let relative = paid(Some(MergeRule::Relative), [100, 100]);
    let highest = paid(Some(MergeRule::Highest), [100, 100]);
    let mut widened = base.clone();
    let fields = &mut widened.declared[0].fields;
    fields.push(DeclaredFieldRecord {
        name: "gems".to_owned(),
        ..fields[0].clone()
    });
    for (ours, theirs, kept) in [
        (&relative, &widened, MergeRule::Relative),
        (&widened, &relative, MergeRule::Relative),
        (&relative, &highest, MergeRule::Relative),
        (&highest, &relative, MergeRule::Highest),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(rule_of(&merge.record), Some(kept));
    }
}
