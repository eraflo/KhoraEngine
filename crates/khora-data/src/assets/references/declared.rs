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

//! [`declared_references`], the asset references of the components declared
//! while the engine runs.

use khora_core::asset::NamedAsset;
use khora_core::script::{ErgonType, ScriptValue};

use crate::ecs::World;

/// Appends to `out` every asset named by a field of a declared component in `world`.
///
/// A field typed with an asset kind names its value's uuid as that kind,
/// through optionals and arrays (`Prefab?`, `Sound[]`, `Prefab?[]`); a `null`
/// names nothing.
pub fn declared_references(world: &World, out: &mut Vec<NamedAsset>) {
    for vtable in world.components().iter() {
        if vtable.rust.is_some() {
            continue;
        }
        let Some(layout) = vtable.columns.packed() else {
            continue;
        };
        let asset_fields: Vec<(usize, &ErgonType)> = (0..layout.fields().len())
            .filter_map(|slot| layout.ty(slot).map(|ty| (slot, ty)))
            .filter(|(_, ty)| names_assets(ty))
            .collect();
        if asset_fields.is_empty() {
            continue;
        }
        for entity in world.holders(vtable.key) {
            let Some(row) = world.row(entity, vtable.key) else {
                continue;
            };
            for (slot, ty) in &asset_fields {
                if let Some(value) = row.field(*slot) {
                    collect(ty, &value, out);
                }
            }
        }
    }
}

/// Returns whether a field of type `ty` can name an asset.
fn names_assets(ty: &ErgonType) -> bool {
    match ty {
        ErgonType::Asset(_) => true,
        ErgonType::Optional(inner) | ErgonType::Array(inner) => names_assets(inner),
        _ => false,
    }
}

/// Appends the assets `value`, of type `ty`, names.
fn collect(ty: &ErgonType, value: &ScriptValue, out: &mut Vec<NamedAsset>) {
    match (ty, value) {
        (_, ScriptValue::Null) => {}
        (ErgonType::Asset(kind), ScriptValue::Asset(uuid)) => out.push(NamedAsset {
            uuid: *uuid,
            kind: *kind,
        }),
        (ErgonType::Optional(inner), value) => collect(inner, value, out),
        (ErgonType::Array(inner), ScriptValue::Array(items)) => {
            for item in items {
                collect(inner, item, out);
            }
        }
        _ => {}
    }
}
