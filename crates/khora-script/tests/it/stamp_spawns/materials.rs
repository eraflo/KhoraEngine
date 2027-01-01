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

//! `e.SetMaterial(m)`: an entity given a material, by its asset identity.

use super::*;
use crate::support::{
    build_with_engine, refused_at_with_engine, run_with_commands, spawning_host, SUBJECT,
};

/// The material's identity.
fn stone() -> AssetUUID {
    AssetUUID::from_bytes([0x5a; 16])
}

/// **`e.SetMaterial(m)` queues the material for the entity.**
#[test]
fn set_material_queues_the_material_for_the_entity() {
    let program = build_with_engine(
        ENGINE,
        "fn void Paint(Entity e, Material m) { e.SetMaterial(m); }",
    );

    let (_, commands) = run_with_commands(
        spawning_host(),
        &program,
        "Paint",
        &[Value::Entity(SUBJECT), Value::Asset(as_material(stone()))],
    );

    assert_eq!(
        commands,
        vec![WorldCommand::SetMaterial {
            entity: SUBJECT,
            material: as_material(stone()),
        }]
    );
}

/// A `Material?` holding a material is taken as a `Material` is.
#[test]
fn set_material_takes_an_optional_holding_one() {
    let program = build_with_engine(
        ENGINE,
        "fn void Paint(Entity e, Material? m) { e.SetMaterial(m); }",
    );

    let (_, commands) = run_with_commands(
        spawning_host(),
        &program,
        "Paint",
        &[Value::Entity(SUBJECT), Value::Asset(as_material(stone()))],
    );

    assert_eq!(
        commands,
        vec![WorldCommand::SetMaterial {
            entity: SUBJECT,
            material: as_material(stone()),
        }]
    );
}

/// A behavior gives itself the material its field holds.
#[test]
fn a_behavior_sets_its_own_material() {
    build_with_engine(
        ENGINE,
        "behavior Painted {
             Material? look;
             void Update(float dt) { this.SetMaterial(look); }
         }",
    );
}

/// **A `null` material faults** — "`m` is `null`" — and queues nothing.
#[test]
fn a_null_material_faults() {
    let program = build_with_engine(
        ENGINE,
        "fn void Paint(Entity e, Material? m) { e.SetMaterial(m); }",
    );

    let ran = run_on(
        &program,
        "Paint",
        &[Value::Entity(SUBJECT), Value::Null],
        spawning_host(),
    );

    let fault = fault_of(&ran);
    assert!(fault.contains("`m` is `null`"), "{fault}");
    assert!(ran.commands.is_empty(), "{:?}", ran.commands);
}

/// **Another kind of asset is refused** where it is passed: a mesh is not a
/// material.
#[test]
fn another_asset_kind_is_refused() {
    build_with_engine(
        ENGINE,
        "fn void Paint(Entity e, Material? m) { e.SetMaterial(m); }",
    );
    refused_at_with_engine(
        ENGINE,
        "fn void Paint(Entity e, Mesh? m) { e.SetMaterial(m); }",
        "(m)",
        &["`Material", "`Mesh?`"],
    );
}

/// **A texture passed as a material faults the turn**, which queues nothing:
/// the value names its own kind, and a material is checked at run time too.
#[test]
fn set_material_of_another_kind_faults() {
    let program = build_with_engine(
        ENGINE,
        "fn void Paint(Entity e, Material m) { e.SetMaterial(m); }",
    );
    let texture = ScriptAsset::new(NamedAsset::asset(stone(), kinds::TEXTURE));

    let ran = run_on(
        &program,
        "Paint",
        &[Value::Entity(SUBJECT), Value::Asset(texture)],
        spawning_host(),
    );

    let fault = fault_of(&ran);
    assert!(fault.contains("Material"), "{fault}");
    assert!(ran.commands.is_empty(), "{:?}", ran.commands);
}

/// **`SetMaterial` is the language's**, as `Set` is: a behavior's member
/// may not take the name, which `this.SetMaterial(…)` would never reach.
#[test]
fn a_member_named_set_material_is_refused() {
    refused_at_with_engine(
        ENGINE,
        "behavior Painted {
             Material? look;
             void SetMaterial(Material? m) { look = m; }
             void Update(float dt) { this.SetMaterial(look); }
         }",
        "SetMaterial(Material? m)",
        &["SetMaterial"],
    );
}
