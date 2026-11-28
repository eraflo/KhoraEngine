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
            ("bullet", ScriptValue::Asset(bullet)),
            ("shot", ScriptValue::Asset(shot)),
            ("rounds", ScriptValue::Int(6)),
        ],
    );
    spawn_gun(&mut world, gun, &[("bullet", ScriptValue::Asset(rocket))]);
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
                    ScriptValue::Array(vec![ScriptValue::Asset(shot), ScriptValue::Asset(echo)]),
                ),
                (
                    "spawns".to_owned(),
                    ScriptValue::Array(vec![ScriptValue::Asset(rocket), ScriptValue::Null]),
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
