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

//! The asset references of components a script declares.

use super::*;

/// A declared component names the value of each asset-typed field as that
/// field's kind; a `null` names nothing, nor does a field of another type.
#[test]
fn a_declared_component_lists_its_asset_fields() {
    let mut world = World::new();
    let gun = declare_gun(&mut world);
    let bullet = AssetUUID::new_v5("prefabs/bullet.kprefab");
    let shot = AssetUUID::new_v5("sounds/shot.ogg");
    let rocket = AssetUUID::new_v5("prefabs/rocket.kprefab");
    spawn_gun(
        &mut world,
        gun,
        &[
            (
                "bullet",
                ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                    khora_core::asset::NamedAsset::asset(bullet, kinds::PREFAB),
                )),
            ),
            (
                "shot",
                ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                    khora_core::asset::NamedAsset::asset(shot, kinds::SOUND),
                )),
            ),
            ("rounds", ScriptValue::Int(6)),
        ],
    );
    spawn_gun(
        &mut world,
        gun,
        &[(
            "bullet",
            ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(rocket, kinds::PREFAB),
            )),
        )],
    );
    spawn_gun(&mut world, gun, &[]);

    let mut out = Vec::new();
    declared_references(&world, &mut out);

    assert_eq!(
        out.into_iter().collect::<HashSet<_>>(),
        HashSet::from([
            named(bullet, kinds::PREFAB),
            named(shot, kinds::SOUND),
            named(rocket, kinds::PREFAB),
        ])
    );
}

/// A Rust component is no declared one: a world declaring nothing names
/// nothing through its declarations.
#[test]
fn a_world_without_declared_components_lists_nothing() {
    let mut world = world();
    world.spawn((Transform::identity(), Loadout::default()));

    let mut out = Vec::new();
    declared_references(&world, &mut out);

    assert!(out.is_empty(), "{out:?}");
}

/// A declared array names each of its items as the field's kind, through an
/// optional item type; a `null` item names nothing.
#[test]
fn a_declared_array_lists_each_asset_it_holds() {
    let mut world = World::new();
    let armory = declare_armory(&mut world);
    let shot = AssetUUID::new_v5("sounds/shot.ogg");
    let echo = AssetUUID::new_v5("sounds/echo.ogg");
    let rocket = AssetUUID::new_v5("prefabs/rocket.kprefab");
    let entity = world.spawn(Transform::identity());
    world
        .add_runtime_component(
            entity,
            armory,
            &ScriptValue::Struct(vec![
                (
                    "shots".to_owned(),
                    ScriptValue::Array(vec![
                        ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                            khora_core::asset::NamedAsset::asset(shot, kinds::SOUND),
                        )),
                        ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                            khora_core::asset::NamedAsset::asset(echo, kinds::SOUND),
                        )),
                    ]),
                ),
                (
                    "spawns".to_owned(),
                    ScriptValue::Array(vec![
                        ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                            khora_core::asset::NamedAsset::asset(rocket, kinds::PREFAB),
                        )),
                        ScriptValue::Null,
                    ]),
                ),
            ]),
        )
        .expect("`Armory` attaches");

    let mut out = Vec::new();
    declared_references(&world, &mut out);

    assert_eq!(
        out.len(),
        3,
        "one entry per asset, none for a null: {out:?}"
    );
    assert_eq!(
        out.into_iter().collect::<HashSet<_>>(),
        HashSet::from([
            named(shot, kinds::SOUND),
            named(echo, kinds::SOUND),
            named(rocket, kinds::PREFAB),
        ])
    );
}

/// Declares the component `name` with each `(field, type)` of `fields`, every
/// default `null`; returns its key.
fn declare_typed(world: &mut World, name: &str, fields: &[(&str, ErgonType)]) -> ComponentKey {
    let layout = PackedLayout::typed(
        fields
            .iter()
            .map(|(field, ty)| PackedField {
                name: (*field).to_owned(),
                kind: FieldKind::of(ty),
                default: ScriptValue::Null,
            })
            .collect(),
        fields.iter().map(|(_, ty)| ty.clone()).collect(),
    )
    .expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: name.to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .unwrap_or_else(|e| panic!("`{name}` registers: {e}"))
}

/// The script value naming the asset `uuid` of `kind`, in `form`.
fn held(uuid: AssetUUID, kind: AssetKind, form: ReferenceForm) -> ScriptValue {
    ScriptValue::Asset(ScriptAsset::new(NamedAsset { uuid, kind, form }))
}

/// `struct Loot { Texture? icon; int n; }`, as a field's type knows it.
fn loot() -> ErgonType {
    ErgonType::Struct {
        name: "Loot".to_owned(),
        fields: Some(vec![
            (
                "icon".to_owned(),
                optional(ErgonType::Asset(kinds::TEXTURE)),
            ),
            ("n".to_owned(), ErgonType::Int),
        ]),
    }
}

/// **An asset in a script's struct is named**, as the struct's field says,
/// in a struct field and in an array of them.
#[test]
fn an_asset_in_a_script_struct_is_named() {
    let mut world = World::new();
    let chest = declare_typed(
        &mut world,
        "Chest",
        &[("loot", loot()), ("spares", array(loot()))],
    );
    let icon = AssetUUID::new_v5("textures/icon.png");
    let spare = AssetUUID::new_v5("textures/spare.png");
    let entity = world.spawn(Transform::identity());
    world
        .add_runtime_component(
            entity,
            chest,
            &ScriptValue::Struct(vec![
                (
                    "loot".to_owned(),
                    ScriptValue::Struct(vec![
                        (
                            "icon".to_owned(),
                            held(icon, kinds::TEXTURE, ReferenceForm::Asset),
                        ),
                        ("n".to_owned(), ScriptValue::Int(1)),
                    ]),
                ),
                (
                    "spares".to_owned(),
                    ScriptValue::Array(vec![ScriptValue::Struct(vec![(
                        "icon".to_owned(),
                        held(spare, kinds::TEXTURE, ReferenceForm::Asset),
                    )])]),
                ),
            ]),
        )
        .expect("`Chest` attaches");

    let mut out = Vec::new();
    declared_references(&world, &mut out);

    assert_eq!(
        out.into_iter().collect::<HashSet<_>>(),
        HashSet::from([named(icon, kinds::TEXTURE), named(spare, kinds::TEXTURE)])
    );
}

/// **An asset in an `any` slot is named with its own kind and form**, at any
/// depth of the value it holds; so is one in a struct that holds itself,
/// whose fields no type lists.
#[test]
fn an_asset_in_an_any_slot_is_named() {
    let mut world = World::new();
    let stash = declare_typed(
        &mut world,
        "Stash",
        &[
            ("held", ErgonType::Any),
            ("deep", ErgonType::Any),
            ("tree", ErgonType::named_struct("Tree")),
        ],
    );
    let shot = AssetUUID::new_v5("sounds/shot.ogg");
    let skin = AssetUUID::new_v5("textures/skin.png");
    let rock = AssetUUID::new();
    let leaf = AssetUUID::new_v5("meshes/leaf.obj");
    let entity = world.spawn(Transform::identity());
    world
        .add_runtime_component(
            entity,
            stash,
            &ScriptValue::Struct(vec![
                (
                    "held".to_owned(),
                    held(shot, kinds::SOUND, ReferenceForm::Asset),
                ),
                (
                    "deep".to_owned(),
                    ScriptValue::Struct(vec![
                        (
                            "skins".to_owned(),
                            ScriptValue::Array(vec![
                                held(skin, kinds::TEXTURE, ReferenceForm::Asset),
                                ScriptValue::Null,
                            ]),
                        ),
                        (
                            "model".to_owned(),
                            held(rock, kinds::MESH, ReferenceForm::Made),
                        ),
                    ]),
                ),
                (
                    "tree".to_owned(),
                    ScriptValue::Struct(vec![(
                        "leaf".to_owned(),
                        held(leaf, kinds::MESH, ReferenceForm::Asset),
                    )]),
                ),
            ]),
        )
        .expect("`Stash` attaches");

    let mut out = Vec::new();
    declared_references(&world, &mut out);

    assert_eq!(
        out.into_iter().collect::<HashSet<_>>(),
        HashSet::from([
            named(shot, kinds::SOUND),
            named(skin, kinds::TEXTURE),
            made(rock, kinds::MESH),
            named(leaf, kinds::MESH),
        ])
    );
}

/// **A layout holding a struct of assets, or an `any` slot, is watched**;
/// one whose struct holds no asset is not.
#[test]
fn a_layout_with_a_struct_of_assets_is_watched() {
    let mut world = World::new();
    let chest = declare_typed(&mut world, "Chest", &[("loot", optional(loot()))]);
    let stash = declare_typed(&mut world, "Stash", &[("held", ErgonType::Any)]);
    let score = declare_typed(
        &mut world,
        "Score",
        &[(
            "best",
            ErgonType::Struct {
                name: "Best".to_owned(),
                fields: Some(vec![("n".to_owned(), ErgonType::Int)]),
            },
        )],
    );

    assert!(declared_names_assets(&world, chest), "a struct of assets");
    assert!(declared_names_assets(&world, stash), "an `any` slot");
    assert!(
        !declared_names_assets(&world, score),
        "a struct holding no asset"
    );
}
