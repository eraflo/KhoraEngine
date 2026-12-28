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

//! An inspected entity against its stamp: which of its component values
//! override the stamp's, and the stamp's value to revert one to.
//!
//! A field is known by its path — the object keys from the component's JSON
//! root (`["translation"]`, `["light_type", "Point", "range"]`), down to what a
//! file merges as one: changing an axis overrides the whole position. A
//! component a script declared is compared field by field, by name: its
//! path is the field's name alone.

use super::declared::{field_of, field_overrides, paired_rows};
use khora_sdk::editor_ui::{ComponentOverride, InspectedImprint, PropertyEdit};
use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::khora_data::ecs::World;
use khora_sdk::khora_data::scene::record::{EntityRef, ReferenceWriter};
use khora_sdk::khora_data::scene::{
    component_to_record, imprint_of, stamp_world, steps_to_leaf, ImprintOf, StampSource,
};
use khora_sdk::prelude::ecs::EntityId;
use khora_sdk::{ComponentRegistration, GameWorld};
use serde_json::Value;

/// The components that link an imprint to its stamp, its root and its
/// members: the links, not values of the imprint.
const LINKS: [&str; 2] = ["Imprint", "Member"];

/// The fields of an imprint root's `Transform` that place the imprint in
/// its scene rather than describe the stamp: no override of it.
const PLACEMENT: [&str; 2] = ["translation", "rotation"];

/// What a reference names in a world that has no entity for nothing: an id
/// no entity is ever given.
const NOTHING: EntityId = EntityId {
    index: u32::MAX,
    generation: u32::MAX,
};

/// Returns the paths at which `live` differs from `stamp`.
///
/// Objects are walked key by key and the leaves that differ are reported; a
/// list that differs is reported whole, at the list's path, and so is an
/// object compared against anything but an object. An enum switched to
/// another variant — two single-key objects keyed apart — is reported whole
/// at the enum's path: no path leads into both.
pub fn json_overrides(live: &Value, stamp: &Value) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    walk(live, stamp, &mut Vec::new(), &mut found);
    found
}

fn walk(live: &Value, stamp: &Value, path: &mut Vec<String>, found: &mut Vec<Vec<String>>) {
    match (live, stamp) {
        (Value::Object(ours), Value::Object(theirs)) => {
            let switched =
                ours.len() == 1 && theirs.len() == 1 && ours.keys().next() != theirs.keys().next();
            if switched {
                found.push(path.clone());
                return;
            }
            for (key, value) in ours {
                path.push(key.clone());
                match theirs.get(key) {
                    Some(other) => walk(value, other, path, found),
                    None => found.push(path.clone()),
                }
                path.pop();
            }
            for key in theirs.keys().filter(|key| !ours.contains_key(*key)) {
                path.push(key.clone());
                found.push(path.clone());
                path.pop();
            }
        }
        _ => {
            if !same(live, stamp) {
                found.push(path.clone());
            }
        }
    }
}

/// Returns whether two values are the same value.
///
/// A float the inspector widened from a component's `f32` is the same as that
/// `f32`; integers are compared exactly.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            if x.is_f64() || y.is_f64() {
                match (x.as_f64(), y.as_f64()) {
                    (Some(x), Some(y)) => (x as f32) == (y as f32),
                    _ => false,
                }
            } else {
                x == y
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, value)| y.get(key).is_some_and(|other| same(value, other)))
        }
        _ => a == b,
    }
}

/// Returns `live` with the stamp's value at `path`, or without the key where
/// the stamp has none.
pub fn reverted(live: &Value, stamp: &Value, path: &[String]) -> Value {
    let mut out = live.clone();
    revert_into(&mut out, stamp, path);
    out
}

fn revert_into(live: &mut Value, stamp: &Value, path: &[String]) {
    let Some((first, rest)) = path.split_first() else {
        *live = stamp.clone();
        return;
    };
    let theirs = match stamp {
        Value::Object(map) => map.get(first),
        _ => None,
    };
    let Value::Object(ours) = live else {
        // The live value is not an object here: it differs whole.
        *live = stamp.clone();
        return;
    };
    match (ours.get_mut(first), theirs) {
        (Some(child), Some(other)) => revert_into(child, other, rest),
        (None, Some(other)) => {
            ours.insert(first.clone(), other.clone());
        }
        (Some(_), None) => {
            ours.remove(first);
        }
        (None, None) => {}
    }
}

/// Returns the values of `reg`'s component on `entity` that `live` holds otherwise than
/// `stamp`, its two JSON forms.
///
/// Each is a value a file merges as one: an axis moved names the whole position.
pub(crate) fn overridden(
    reg: &ComponentRegistration,
    world: &World,
    entity: EntityId,
    live: &Value,
    stamp: &Value,
) -> Vec<Vec<String>> {
    let mut paths = json_overrides(live, stamp);
    if paths.is_empty() {
        return paths;
    }
    let Some(Ok(value)) = component_to_record(reg, world, entity, &mut Unnamed) else {
        return paths;
    };
    for path in &mut paths {
        path.truncate(steps_to_leaf(reg, &value, path));
    }
    // The leaves of one value come one after another.
    paths.dedup();
    paths
}

/// Writes every reference alike: only the shape of the value is looked at.
struct Unnamed;

impl ReferenceWriter for Unnamed {
    fn write_entity(&mut self, _entity: EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

/// Returns `value`, read in `from`, with every entity it names named as the
/// entity of the same identity in `to`.
///
/// Otherwise an index both worlds share would read as another entity. An
/// entity is the `{ index, generation }` object an `EntityId` serializes as. A
/// reference to nothing, or to an entity `to` lacks, names `to`'s nothing: the
/// entity a load gives every reference that has no target.
pub(crate) fn rebound(value: &Value, from: &World, to: &World) -> Value {
    match value {
        Value::Object(map) if is_entity(map) => {
            let entity = EntityId {
                index: map["index"].as_u64().unwrap_or(0) as u32,
                generation: map["generation"].as_u64().unwrap_or(0) as u32,
            };
            let twin = from
                .persistent_id(entity)
                .and_then(|id| to.entity_with_id(id))
                .or_else(|| to.nowhere_entity())
                .unwrap_or(NOTHING);
            serde_json::to_value(twin).unwrap_or(Value::Null)
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), rebound(value, from, to)))
                .collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| rebound(item, from, to)).collect())
        }
        other => other.clone(),
    }
}

fn is_entity(map: &serde_json::Map<String, Value>) -> bool {
    map.len() == 2
        && map.get("index").is_some_and(Value::is_u64)
        && map.get("generation").is_some_and(Value::is_u64)
}

/// Returns `entity` seen against the stamp of the innermost imprint it belongs to.
///
/// `None` when it is no part of an imprint. The editor keeps the stamp's
/// expansion across frames and calls [`inspect_against`]; this does all in one call.
#[cfg_attr(not(test), allow(dead_code))]
pub fn inspect_stamp(
    world: &GameWorld,
    entity: EntityId,
    stamps: &dyn StampSource,
) -> Option<InspectedImprint> {
    let imprint = imprint_of(world.inner_world(), entity)?;
    let scratch = stamp_world(world.inner_world(), &imprint, stamps).ok()?;
    inspect_against(world.inner_world(), entity, &imprint, &scratch)
}

/// Returns `entity` seen against `scratch`, its imprint's stamp expanded under the root.
///
/// What [`inspect_stamp`] builds, kept by a caller that inspects the same
/// imprint frame after frame.
pub(crate) fn inspect_against(
    world: &World,
    entity: EntityId,
    imprint: &ImprintOf,
    scratch: &World,
) -> Option<InspectedImprint> {
    let id = world.persistent_id(entity)?;
    let twin = scratch.entity_with_id(id)?;
    let is_root = entity == imprint.root;

    let mut components = Vec::new();
    let mut removed = Vec::new();
    let mut stamp_json = Vec::new();
    for reg in inventory::iter::<ComponentRegistration> {
        // What the engine derives is rebuilt, never authored: no override.
        if !reg.is_saved()
            || LINKS.contains(&reg.type_name)
            || (is_root && reg.type_name == "Parent")
        {
            continue;
        }
        let live = (reg.to_json)(world, entity);
        let stamp = (reg.to_json)(scratch, twin).map(|value| rebound(&value, scratch, world));
        match (live, stamp) {
            (Some(live), Some(stamp)) => {
                let mut fields = overridden(reg, world, entity, &live, &stamp);
                if is_root && reg.type_name == "Transform" {
                    fields.retain(|path| {
                        !path
                            .first()
                            .is_some_and(|first| PLACEMENT.contains(&first.as_str()))
                    });
                }
                if !fields.is_empty() {
                    components.push(ComponentOverride {
                        type_name: reg.type_name.to_owned(),
                        added: false,
                        fields,
                    });
                }
                stamp_json.push((reg.type_name.to_owned(), stamp));
            }
            (Some(_), None) => components.push(ComponentOverride {
                type_name: reg.type_name.to_owned(),
                added: true,
                fields: Vec::new(),
            }),
            (None, Some(stamp)) => {
                removed.push(reg.type_name.to_owned());
                stamp_json.push((reg.type_name.to_owned(), stamp));
            }
            (None, None) => {}
        }
    }

    let mut stamp_declared = Vec::new();
    for row in paired_rows(world, entity, scratch, twin) {
        match (row.live, row.stamp) {
            (Some(live), Some(stamp)) => {
                let fields = field_overrides(&live, &stamp);
                if !fields.is_empty() {
                    components.push(ComponentOverride {
                        type_name: row.name.clone(),
                        added: false,
                        fields: fields.into_iter().map(|field| vec![field]).collect(),
                    });
                }
                stamp_declared.push((row.name, stamp));
            }
            (Some(_), None) => components.push(ComponentOverride {
                type_name: row.name,
                added: true,
                fields: Vec::new(),
            }),
            (None, Some(stamp)) => {
                removed.push(row.name.clone());
                stamp_declared.push((row.name, stamp));
            }
            (None, None) => {}
        }
    }

    Some(InspectedImprint {
        root: imprint.root,
        stamp: imprint.stamp,
        stamp_path: None,
        is_root,
        components,
        removed,
        stamp_json,
        stamp_declared,
        read_only: false,
    })
}

/// Returns the edits that take every member of `imprint` back to `scratch`, its expanded stamp.
///
/// Each value override reverted, each component the imprint added removed,
/// each it removed restored. The root's placement stays: it is the scene's.
pub fn revert_imprint(world: &World, imprint: &ImprintOf, scratch: &World) -> Vec<PropertyEdit> {
    let mut edits = Vec::new();
    for twin in scratch.iter_entities() {
        let Some(id) = scratch.persistent_id(twin) else {
            continue;
        };
        let Some(member) = world.entity_with_id(id) else {
            continue;
        };
        let is_root = member == imprint.root;
        for reg in inventory::iter::<ComponentRegistration> {
            if !reg.is_saved()
                || LINKS.contains(&reg.type_name)
                || (is_root && reg.type_name == "Parent")
            {
                continue;
            }
            let type_name = reg.type_name.to_owned();
            let stamp = (reg.to_json)(scratch, twin).map(|value| rebound(&value, scratch, world));
            match ((reg.to_json)(world, member), stamp) {
                (Some(live), Some(stamp)) => {
                    let value = overridden(reg, world, member, &live, &stamp)
                        .iter()
                        .filter(|path| {
                            !(is_root
                                && reg.type_name == "Transform"
                                && path
                                    .first()
                                    .is_some_and(|first| PLACEMENT.contains(&first.as_str())))
                        })
                        .fold(live.clone(), |value, path| reverted(&value, &stamp, path));
                    if value != live {
                        edits.push(PropertyEdit::SetComponentJson {
                            entity: member,
                            type_name,
                            value,
                        });
                    }
                }
                (Some(_), None) => edits.push(PropertyEdit::RemoveComponent {
                    entity: member,
                    type_name,
                }),
                (None, Some(stamp)) => edits.push(PropertyEdit::InsertComponentJson {
                    entity: member,
                    type_name,
                    value: stamp,
                }),
                (None, None) => {}
            }
        }
        edits.extend(revert_declared(world, member, scratch, twin));
    }
    edits
}

/// Returns the edits that take `member`'s declared components back to `twin`'s.
///
/// `twin` is its counterpart in the stamp's expansion: each field set apart
/// is set back, a component added removed, one removed added with its values.
fn revert_declared(
    world: &World,
    member: EntityId,
    scratch: &World,
    twin: EntityId,
) -> Vec<PropertyEdit> {
    let mut edits = Vec::new();
    for row in paired_rows(world, member, scratch, twin) {
        let set = |field: String, value: ScriptValue| PropertyEdit::SetDeclaredField {
            entity: member,
            component: row.name.clone(),
            field,
            value,
        };
        match (&row.live, &row.stamp) {
            (Some(live), Some(stamp)) => edits.extend(
                field_overrides(live, stamp)
                    .into_iter()
                    .filter_map(|field| {
                        let value = field_of(stamp, &field)?.clone();
                        Some(set(field, value))
                    }),
            ),
            (Some(_), None) => edits.push(PropertyEdit::RemoveDeclared {
                entity: member,
                component: row.name.clone(),
            }),
            (None, Some(stamp)) => {
                edits.push(PropertyEdit::AddDeclared {
                    entity: member,
                    component: row.name.clone(),
                });
                edits.extend(
                    stamp
                        .iter()
                        .map(|(field, value)| set(field.clone(), value.clone())),
                );
            }
            (None, None) => {}
        }
    }
    edits
}

#[cfg(test)]
mod tests;
