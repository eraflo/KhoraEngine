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

use crate::ecs::{Tick, World};

/// Appends to `out` every asset named by a field of a declared component in `world`.
///
/// A field typed with an asset kind names its value's uuid as that kind,
/// through optionals and arrays (`Prefab?`, `Sound[]`, `Prefab?[]`); a `null`
/// names nothing.
pub fn declared_references(world: &World, out: &mut Vec<NamedAsset>) {
    collect_rows(world, None, out);
}

/// Appends to `out` every asset named by a field of a declared component row written since `since`.
///
/// As [`declared_references`], over the rows written after `since` only;
/// `Tick(0)` reads every row.
pub fn declared_references_changed(world: &World, since: Tick, out: &mut Vec<NamedAsset>) {
    collect_rows(world, Some(since), out);
}

/// Appends what the declared rows name: every row, or those written after `since` when given.
fn collect_rows(world: &World, since: Option<Tick>, out: &mut Vec<NamedAsset>) {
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
        let holders = match since {
            Some(since) => world.holders_changed_since(vtable.key, since),
            None => world.holders(vtable.key),
        };
        for entity in holders {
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

/// Appends to `out` every asset the rows of the declared component `key` page `page_id` holds name.
pub(crate) fn declared_page_references(
    world: &World,
    key: crate::ecs::ComponentKey,
    page_id: usize,
    out: &mut Vec<NamedAsset>,
) {
    let Some(layout) = world
        .components()
        .vtable(key)
        .and_then(|vtable| vtable.columns.packed())
    else {
        return;
    };
    let asset_fields: Vec<(usize, &ErgonType)> = (0..layout.fields().len())
        .filter_map(|slot| layout.ty(slot).map(|ty| (slot, ty)))
        .filter(|(_, ty)| names_assets(ty))
        .collect();
    for entity in world.page_holders(key, page_id) {
        let Some(row) = world.row(entity, key) else {
            continue;
        };
        for (slot, ty) in &asset_fields {
            if let Some(value) = row.field(*slot) {
                collect(ty, &value, out);
            }
        }
    }
}

/// Returns whether a field of the declared component `key` in `world` can name an asset.
pub(crate) fn declared_names_assets(world: &World, key: crate::ecs::ComponentKey) -> bool {
    let Some(vtable) = world.components().vtable(key) else {
        return false;
    };
    let Some(layout) = vtable.columns.packed() else {
        return false;
    };
    (0..layout.fields().len()).any(|slot| layout.ty(slot).is_some_and(names_assets))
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
        (ErgonType::Asset(kind), ScriptValue::Asset(uuid)) => {
            out.push(NamedAsset::asset(*uuid, *kind));
        }
        (ErgonType::Optional(inner), value) => collect(inner, value, out),
        (ErgonType::Array(inner), ScriptValue::Array(items)) => {
            for item in items {
                collect(inner, item, out);
            }
        }
        _ => {}
    }
}
