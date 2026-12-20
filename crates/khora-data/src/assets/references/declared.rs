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

use crate::ecs::{FieldKind, PackedLayout, Tick, World};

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
        let asset_fields = asset_slots(layout);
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
            for slot in &asset_fields {
                if let Some(value) = row.field(*slot) {
                    collect(&value, out);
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
    let asset_fields = asset_slots(layout);
    for entity in world.page_holders(key, page_id) {
        let Some(row) = world.row(entity, key) else {
            continue;
        };
        for slot in &asset_fields {
            if let Some(value) = row.field(*slot) {
                collect(&value, out);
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
    !asset_slots(layout).is_empty()
}

/// Returns the slots of `layout` an asset can sit in.
///
/// Those of a type that can hold one, and the untyped ones held out of line,
/// whose values say nothing of their shape until read.
fn asset_slots(layout: &PackedLayout) -> Vec<usize> {
    (0..layout.fields().len())
        .filter(|&slot| match layout.ty(slot) {
            Some(ty) => names_assets(ty),
            None => layout.fields()[slot].kind == FieldKind::Value,
        })
        .collect()
}

/// Returns whether a field of type `ty` can name an asset.
///
/// A value names its own assets, so what matters is whether one can sit in
/// it: an asset field, at any depth of optionals, arrays and structs, and any
/// slot whose shape is not written (`any`, a struct read without its fields).
fn names_assets(ty: &ErgonType) -> bool {
    match ty {
        ErgonType::Asset(_) | ErgonType::Any | ErgonType::Struct { fields: None, .. } => true,
        ErgonType::Optional(inner) | ErgonType::Array(inner) => names_assets(inner),
        ErgonType::Struct {
            fields: Some(fields),
            ..
        } => fields.iter().any(|(_, ty)| names_assets(ty)),
        _ => false,
    }
}

/// Appends the assets `value` names, at any depth: each says its kind and form.
fn collect(value: &ScriptValue, out: &mut Vec<NamedAsset>) {
    match value {
        ScriptValue::Asset(asset) => out.push(asset.named()),
        ScriptValue::Array(items) => items.iter().for_each(|item| collect(item, out)),
        ScriptValue::Struct(fields) => fields.iter().for_each(|(_, field)| collect(field, out)),
        _ => {}
    }
}
