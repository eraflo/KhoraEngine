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

//! Lists and structs a script's component holds.

use khora_core::asset::{kinds, AssetUUID, NamedAsset};
use khora_core::script::{ErgonType, ScriptAsset, ScriptValue};

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};

/// The component the script declares here.
pub(super) const CHEST: &str = "SheetChest";

/// A field of the script's component: its name, its type and what a new row holds in it.
pub(super) type Field = (&'static str, ErgonType, ScriptValue);

/// A text.
pub(super) fn text(text: &str) -> ScriptValue {
    ScriptValue::Str(text.to_owned())
}

/// A list of texts.
pub(super) fn texts(texts: &[&str]) -> ScriptValue {
    ScriptValue::Array(texts.iter().map(|one| text(one)).collect())
}

/// A struct of `fields`.
pub(super) fn a_struct(fields: &[(&str, ScriptValue)]) -> ScriptValue {
    let fields = fields.iter();
    ScriptValue::Struct(
        fields
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect(),
    )
}

/// The type of a list of `of`.
pub(super) fn list_of(of: ErgonType) -> ErgonType {
    ErgonType::Array(Box::new(of))
}

/// The type of the struct `name` of `fields`.
pub(super) fn struct_of(name: &str, fields: &[(&str, ErgonType)]) -> ErgonType {
    let fields = fields.iter();
    let fields = fields.map(|(name, ty)| ((*name).to_owned(), ty.clone()));
    ErgonType::Struct {
        name: name.to_owned(),
        fields: Some(fields.collect()),
    }
}

/// The layout of a component of `fields`.
pub(super) fn layout(fields: &[Field]) -> PackedLayout {
    let packed = fields.iter().map(|(name, ty, default)| PackedField {
        name: (*name).to_owned(),
        kind: FieldKind::of(ty),
        default: default.clone(),
    });
    let types = fields.iter().map(|(_, ty, _)| ty.clone()).collect();
    PackedLayout::typed(packed.collect(), types).expect("a valid layout")
}

/// A level whose entity 1 holds the component, laid out by `layout`, with `values`.
pub(super) fn chest_level(layout: PackedLayout, values: &[(&str, ScriptValue)]) -> SceneRecord {
    level(|world| {
        world
            .register_runtime_component(RuntimeComponentDecl {
                name: CHEST.to_owned(),
                domain: SemanticDomain::Physics,
                provenance: ComponentProvenance::Authored,
                resumable: false,
                layout,
            })
            .expect("the name is free");
        let key = world.components().key_named(CHEST).expect("declared");
        let entity = place(world, 1, crate::ecs::Transform::identity());
        world
            .add_runtime_component(entity, key, &a_struct(values))
            .expect("the values fit");
    })
}

/// What a sheet taken from `was` to `now` makes of `today`, each the value of the only field,
/// called `held`, of type `ty`.
fn merged_field(
    ty: &ErgonType,
    [was, now, today]: [ScriptValue; 3],
) -> (ScriptValue, Vec<ReportEntry>) {
    // One declaration for the three: a default is part of it.
    let layout = layout(&[("held", ty.clone(), was.clone())]);
    let of = |value| chest_level(layout.clone(), &[("held", value)]);
    let (merged, report) = laid(&of(was), &of(now), &of(today));
    (chest_field(&merged, "held"), report)
}

/// The value entity 1 of `record` holds in the component's `field`.
#[track_caller]
pub(super) fn chest_field(record: &SceneRecord, field: &str) -> ScriptValue {
    let world = opened(record);
    let key = world.components().key_named(CHEST).expect("declared");
    let vtable = world.components().vtable(key).expect("declared");
    let layout = vtable.columns.packed().expect("a script's");
    let slot = layout.slot_of(field).expect("a field of it");
    let row = world.row(at(&world, 1), key).expect("it holds one");
    row.field(slot).expect("a field of it")
}

/// The player filled a slot and used another, the patch put one first and worked on one.
#[test]
fn a_scripts_list_is_merged_by_its_elements() {
    let slot = struct_of(
        "Slot",
        &[
            ("count", ErgonType::Int),
            ("item", ErgonType::Str),
            ("gems", list_of(ErgonType::Str)),
        ],
    );
    let of = |item: &str, count, gems: &[&str]| {
        a_struct(&[
            ("count", ScriptValue::Int(count)),
            ("item", text(item)),
            ("gems", texts(gems)),
        ])
    };
    let slots = |slots: Vec<ScriptValue>| ScriptValue::Array(slots);
    let was = slots(vec![of("sword", 1, &["ruby"]), of("potion", 3, &[])]);
    let now = slots(vec![
        of("sword", 1, &["ruby", "opal"]),
        of("potion", 2, &[]),
        of("bow", 1, &[]),
    ]);
    let today = slots(vec![
        of("shield", 1, &[]),
        of("sword", 1, &["jade", "ruby"]),
        of("potion", 3, &["pearl"]),
    ]);
    let (merged, report) = merged_field(&list_of(slot), [was, now, today]);
    let expected = slots(vec![
        of("shield", 1, &[]),
        of("sword", 1, &["jade", "ruby", "opal"]),
        of("potion", 2, &["pearl"]),
        of("bow", 1, &[]),
    ]);
    assert_eq!(merged, expected);
    assert_eq!(report, []);
}

/// A row has no name, so it is known by its place, as a number in it is.
#[test]
fn a_list_of_lists_is_merged_at_both_depths() {
    let grid = |rows: &[&[i64]]| {
        let row =
            |row: &&[i64]| ScriptValue::Array(row.iter().map(|n| ScriptValue::Int(*n)).collect());
        ScriptValue::Array(rows.iter().map(row).collect())
    };
    let ty = list_of(list_of(ErgonType::Int));
    let (merged, report) = merged_field(
        &ty,
        [
            grid(&[&[1, 2], &[3, 4]]),
            grid(&[&[9, 2], &[3, 4]]),
            grid(&[&[1, 8], &[3, 4], &[5, 6]]),
        ],
    );
    assert_eq!(merged, grid(&[&[9, 8], &[3, 4], &[5, 6]]));
    assert_eq!(report, []);
}

#[test]
fn a_scripts_struct_is_merged_field_by_field() {
    let ty = struct_of(
        "Stats",
        &[("armour", ErgonType::Int), ("speed", ErgonType::Float)],
    );
    let of = |armour, speed| {
        a_struct(&[
            ("armour", ScriptValue::Int(armour)),
            ("speed", ScriptValue::Float(speed)),
        ])
    };
    let (merged, report) = merged_field(&ty, [of(1, 1.0), of(5, 1.0), of(1, 2.0)]);
    assert_eq!(merged, of(5, 2.0));
    assert_eq!(report, []);

    let (merged, report) = merged_field(&ty, [of(1, 1.0), of(5, 1.0), of(9, 2.0)]);
    assert_eq!(merged, of(5, 2.0));
    assert_eq!(report.len(), 1, "{report:?}");
    assert_disagrees(&report[0], CHEST, "held");
}

/// What each slot is for is an asset and no text: the player used the potions and bought a bow,
/// the patch made the potions cheaper and sells a shield.
#[test]
fn a_struct_that_names_an_asset_is_known_by_it() {
    let icon = |path: &str| {
        let icon = NamedAsset::asset(AssetUUID::new_v5(path), kinds::TEXTURE);
        ScriptValue::Asset(ScriptAsset::new(icon))
    };
    let fields = [
        ("icon", ErgonType::Asset(kinds::TEXTURE)),
        ("count", ErgonType::Int),
        ("price", ErgonType::Int),
    ];
    let of = |path: &str, count, price| {
        a_struct(&[
            ("icon", icon(path)),
            ("count", ScriptValue::Int(count)),
            ("price", ScriptValue::Int(price)),
        ])
    };
    let slots = |slots: &[ScriptValue]| ScriptValue::Array(slots.to_vec());
    let (bow, shield) = (of("bow.png", 1, 50), of("shield.png", 1, 80));
    let (merged, report) = merged_field(
        &list_of(struct_of("Slot", &fields)),
        [
            slots(&[of("potion.png", 3, 10)]),
            slots(&[of("potion.png", 1, 10), bow.clone()]),
            slots(&[of("potion.png", 3, 5), shield.clone()]),
        ],
    );
    assert_eq!(merged, slots(&[of("potion.png", 1, 5), shield, bow]));
    assert_eq!(report, []);
}
