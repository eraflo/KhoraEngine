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

//! An instance seen against its prefab: which instance an entity belongs to,
//! what its prefab says, and writing its overrides back into the prefab.
//! See the book: concepts/prefabs.md, "Seeing and editing overrides".

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::super::apply::{apply, Identity, LoadFailure};
use super::super::capture::{capture_subtree_in_session, capture_subtree_reporting, SaveError};
use super::super::component_registration::registration_of;
use super::super::record::{
    EntityRef, Record, RecordError, ReferenceReader, ReportEntry, VariantPayload,
};
use super::super::save::scene_as_read;
use super::super::scene_record::SceneRecord;
use super::rekey::{members, remap_value};
use super::sources::{Except, ReadOnce};
use super::{
    collapse, expand, failed, prefab_under, read_prefab, record_from, rows_of, PrefabSource, Stack,
    LINK,
};
use crate::ecs::{Parent, PrefabInstance, World};

/// The fields of a root's `Transform` that place the instance in its scene
/// rather than describe the prefab: never applied with the whole instance.
const PLACEMENT: [&str; 2] = ["translation", "rotation"];

/// The prefab instance an entity belongs to: its root in the live world and
/// the prefab it links to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstanceOf {
    /// The instance root, in the live world.
    pub root: EntityId,
    /// The prefab the root links to.
    pub prefab: AssetUUID,
}

/// What of an instance is written into its prefab.
#[derive(Debug, Clone, PartialEq)]
pub enum PrefabApply {
    /// One field of one component of a member, by its path from the
    /// component's root.
    Field {
        /// The member, in the live world.
        entity: EntityId,
        /// The component's registered name.
        component: String,
        /// Field names from the component's root.
        path: Vec<String>,
    },
    /// One component of a member, whole.
    Component {
        /// The member, in the live world.
        entity: EntityId,
        /// The component's registered name.
        component: String,
    },
    /// Every value override of the instance, and every component added to or
    /// removed from a member.
    Instance,
}

/// Returns the innermost prefab instance whose members include `entity`, if any.
///
/// The instance root is `entity` itself or one of its ancestors.
pub fn instance_of(
    world: &World,
    entity: EntityId,
    prefabs: &dyn PrefabSource,
) -> Option<InstanceOf> {
    let id = world.persistent_id(entity)?;
    let prefabs = ReadOnce::new(prefabs);
    let mut seen = HashSet::new();
    let mut current = Some(entity);
    while let Some(candidate) = current {
        if !seen.insert(candidate) {
            return None;
        }
        if let Some(link) = world.get::<PrefabInstance>(candidate) {
            let root = world.persistent_id(candidate)?;
            let holds = members(link.prefab, root, &prefabs, &mut Stack::new())
                .is_ok_and(|members| members.iter().any(|(_, member)| *member == id));
            if holds {
                return Some(InstanceOf {
                    root: candidate,
                    prefab: link.prefab,
                });
            }
        }
        current = world
            .get::<Parent>(candidate)
            .map(|parent| parent.0)
            .filter(|parent| world.contains(*parent));
    }
    None
}

/// Returns a scratch world holding `instance`'s prefab expanded under the root's identity.
///
/// Each member is found there by its persistent id, with the prefab's values.
///
/// # Errors
/// The instance root is not alive, or the prefab cannot be expanded.
pub fn prefab_world(
    world: &World,
    instance: &InstanceOf,
    prefabs: &dyn PrefabSource,
) -> Result<World, LoadFailure> {
    let root = world
        .persistent_id(instance.root)
        .ok_or_else(|| failed("the instance root is not alive".to_owned()))?;
    // The prefab as the instance compares against it: nothing is loaded from
    // it, so what reading it adapted is not reported.
    let (base, _) = prefab_under(
        instance.prefab,
        root,
        &ReadOnce::new(prefabs),
        &mut Stack::new(),
    )?;
    let mut scratch = World::new();
    apply(&mut scratch, &base, Identity::Keep)?;
    Ok(scratch)
}

/// Returns `instance`'s prefab with `what` written into it from the live world.
///
/// The record is what the prefab's file is to hold: the prefab's own ids, its
/// nested instances as links, never a link to itself. Applying the whole
/// instance writes neither the root's placement nor any member's parent; a
/// component or field applied alone is written as named. A reference to an
/// entity outside the prefab, other than a parent, is written as naming none.
/// See the book: concepts/prefabs.md, "Seeing and editing overrides".
///
/// # Errors
/// The instance's root is not alive, the prefab cannot be read, the instance
/// cannot be captured, an entity is not part of the instance, or a parent would
/// name an entity outside the prefab.
pub fn apply_to_prefab(
    world: &World,
    instance: &InstanceOf,
    what: &PrefabApply,
    prefabs: &dyn PrefabSource,
) -> Result<SceneRecord, SaveError> {
    apply_to_prefab_reporting(world, instance, what, prefabs).map(|(record, _)| record)
}

/// Returns `instance`'s prefab as [`apply_to_prefab`] does, and what the apply left out.
///
/// A member's value only the session holds (a mesh made in code) cannot go
/// into a prefab file: applying the whole instance keeps what the prefab held
/// for that component, and reports it
/// [`ReportKind::NotSaved`](super::super::record::ReportKind::NotSaved) on the
/// member, by its live id.
///
/// A component applied alone is refused when it holds such a value; a field
/// applied alone only when the value it writes holds one, whatever the
/// component's other fields hold.
///
/// # Errors
/// As [`apply_to_prefab`]; also when a component or field applied alone holds
/// a value only the session holds.
pub fn apply_to_prefab_reporting(
    world: &World,
    instance: &InstanceOf,
    what: &PrefabApply,
    prefabs: &dyn PrefabSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), SaveError> {
    let unread = |failure: LoadFailure| SaveError::Prefab(failure.message);
    let prefabs = ReadOnce::new(prefabs);
    let root = world
        .persistent_id(instance.root)
        .ok_or(SaveError::NoSuchEntity(instance.root))?;

    // The prefab in its own ids, expanded, and where each member of the live
    // instance sits in it.
    let record = read_prefab(instance.prefab, &prefabs, &Stack::new()).map_err(unread)?;
    // As this build reads it — today's names and types, nothing retired — so
    // what is written back is the prefab as it now is, whatever was applied.
    let (local, _) = scene_as_read(
        &expand(&record, &prefabs).map_err(unread)?,
        &record.declared,
    )
    .map_err(unread)?;
    let prefab_root = record.entities[0];
    let to_local: HashMap<PersistentId, PersistentId> =
        members(instance.prefab, root, &prefabs, &mut Stack::new())
            .map_err(unread)?
            .into_iter()
            .map(|(path, live)| {
                let local = path[1..]
                    .iter()
                    .fold(path[0], |outer, inner| PersistentId::within(outer, *inner));
                (live, local)
            })
            .collect();
    let in_prefab: HashSet<PersistentId> = local.entities.iter().copied().collect();

    // A value only the session holds is known by what the capture left out:
    // the member holds it, and no file can.
    let (live, left_out) = capture_subtree_reporting(world, instance.root)?;
    let session_only = |live: PersistentId, component: &str| {
        left_out.iter().any(|entry| {
            entry.entity == Some(live) && entry.component.as_deref() == Some(component)
        })
    };
    let only_in_session = |component: &str| {
        SaveError::Prefab(format!(
            "the member's `{component}` lives only in this session (a value made in code): \
             a prefab cannot hold it"
        ))
    };
    let mut reported = Vec::new();

    // The live values, re-keyed into the prefab's ids. A reference to an
    // entity that is no member names none — decided on the live ids, since a
    // scene entity may share an id with one of the prefab's own.
    let members_live: HashSet<PersistentId> = to_local.keys().copied().collect();
    let rekeyed = |captured: &SceneRecord| {
        let mut rows = rows_of(captured);
        for components in rows.values_mut() {
            for (_, value) in components.iter_mut() {
                *value = within_prefab(
                    &remap_value(&within_prefab(value, &members_live), &to_local),
                    &in_prefab,
                );
            }
        }
        rows
    };
    let mut live_rows = rekeyed(&live);
    let mut rows = rows_of(&local);

    // Where a member hangs is written only inside the prefab: a parent the
    // prefab does not hold would leave the member hanging from nothing in
    // every instance.
    let hangs_inside = |component: &str, value: &Record| -> Result<(), SaveError> {
        if component == "Parent" && names_nothing(value) {
            return Err(SaveError::Prefab(
                "the member hangs from an entity outside its prefab: its parent cannot be \
                 applied"
                    .to_owned(),
            ));
        }
        Ok(())
    };
    let member_of = |entity: EntityId| -> Result<(PersistentId, PersistentId), SaveError> {
        let live = world
            .persistent_id(entity)
            .ok_or(SaveError::NoSuchEntity(entity))?;
        let local = to_local
            .get(&live)
            .copied()
            .ok_or_else(|| SaveError::Prefab(format!("{entity:?} is not part of the instance")))?;
        Ok((live, local))
    };
    match what {
        PrefabApply::Field {
            entity,
            component,
            path,
        } => {
            let (live, local_id) = member_of(*entity)?;
            // The capture left out a component holding a value only the
            // session holds: it is read again with that value kept, and only
            // what the field writes is refused for holding one.
            let session_held = session_only(live, component);
            let value = if session_held {
                let kept = rekeyed(&capture_subtree_in_session(world, instance.root)?);
                live_component(&kept, live, component)?
            } else {
                live_component(&live_rows, live, component)?
            };
            hangs_inside(component, &value)?;
            let target = rows.entry(local_id).or_default();
            let written = match target.iter().find(|(name, _)| name == component) {
                Some((_, prefab_value)) => with_field(prefab_value, &value, path),
                None => value,
            };
            if session_held && holds_session_value(component, &written)? {
                return Err(only_in_session(component));
            }
            set_component(target, component, written);
        }
        PrefabApply::Component { entity, component } => {
            let (live, local_id) = member_of(*entity)?;
            if session_only(live, component) {
                return Err(only_in_session(component));
            }
            let value = live_component(&live_rows, live, component)?;
            hangs_inside(component, &value)?;
            set_component(rows.entry(local_id).or_default(), component, value);
        }
        PrefabApply::Instance => {
            for (live, local_id) in &to_local {
                // A member the instance deleted stays the prefab's: a
                // structural difference is the instance's, not a value.
                let Some(components) = live_rows.remove(live) else {
                    continue;
                };
                let is_root = *local_id == prefab_root;
                let target = rows.entry(*local_id).or_default();
                // Where a member hangs is the instance's structure, not a
                // value: its `Parent` is never written.
                let applied: Vec<(String, Record)> = components
                    .into_iter()
                    .filter(|(name, _)| name != LINK || !is_root)
                    .filter(|(name, _)| name != "Parent")
                    .collect();
                let keep_placement = target
                    .iter()
                    .find(|(name, _)| name == "Transform")
                    .map(|(_, value)| value.clone());
                // A value only the session holds is not the member's to
                // write: the prefab keeps its own, and the apply says so.
                for entry in left_out.iter().filter(|entry| entry.entity == Some(*live)) {
                    reported.push(entry.clone());
                }
                target.retain(|(name, _)| {
                    applied.iter().any(|(kept, _)| kept == name)
                        || name == "Parent"
                        || (is_root && name == "Transform")
                        || session_only(*live, name)
                });
                for (name, mut value) in applied {
                    if is_root && name == "Transform" {
                        if let Some(prefab_value) = &keep_placement {
                            for field in PLACEMENT {
                                value = with_field(
                                    &value,
                                    &field_of(prefab_value, field)
                                        .cloned()
                                        .unwrap_or(Record::Unit),
                                    &[field.to_owned()],
                                );
                            }
                        }
                    }
                    set_component(target, &name, value);
                }
            }
        }
    }

    let written = record_from(local.entities.clone(), rows, &[&local, &live]);
    let record = collapse(
        &written,
        &Except {
            source: &prefabs,
            written: instance.prefab,
        },
    )?;
    Ok((record, reported))
}

/// Returns whether `value` holds, anywhere in it, a reference to no entity.
fn names_nothing(value: &Record) -> bool {
    match value {
        Record::Entity(EntityRef::Outside) => true,
        Record::Some(inner) | Record::Newtype { value: inner, .. } => names_nothing(inner),
        Record::Seq(items) | Record::TupleStruct { fields: items, .. } => {
            items.iter().any(names_nothing)
        }
        Record::Struct { fields, .. } => fields.iter().any(|(_, value)| names_nothing(value)),
        _ => false,
    }
}

/// Returns whether `value`, a record of the component `component`, holds a
/// value only a session holds.
///
/// Read through the component's registration, whose reader hears of each such
/// value; a component without one (a declared one) holds none.
///
/// # Errors
/// When the record does not read as the component.
fn holds_session_value(component: &str, value: &Record) -> Result<bool, SaveError> {
    let Some(registration) = registration_of(component) else {
        return Ok(false);
    };
    let mut heard = SessionHeard(false);
    (registration.stage)(value, &mut heard).map_err(|error| {
        SaveError::Prefab(format!(
            "the member's `{component}` does not read back: {error}"
        ))
    })?;
    Ok(heard.0)
}

/// Returns the live value of `component` on the member known as `live`.
fn live_component(
    rows: &HashMap<PersistentId, Vec<(String, Record)>>,
    live: PersistentId,
    component: &str,
) -> Result<Record, SaveError> {
    rows.get(&live)
        .and_then(|components| components.iter().find(|(name, _)| name == component))
        .map(|(_, value)| value.clone())
        .ok_or_else(|| SaveError::Prefab(format!("the member has no `{component}` to apply")))
}

fn set_component(components: &mut Vec<(String, Record)>, name: &str, value: Record) {
    match components.iter_mut().find(|(known, _)| known == name) {
        Some((_, slot)) => *slot = value,
        None => components.push((name.to_owned(), value)),
    }
}

/// Returns `value` with every reference to an entity outside `held` naming none.
fn within_prefab(value: &Record, held: &HashSet<PersistentId>) -> Record {
    match value {
        Record::Entity(EntityRef::Id(id)) if !held.contains(id) => {
            Record::Entity(EntityRef::Outside)
        }
        Record::Some(inner) => Record::Some(Box::new(within_prefab(inner, held))),
        Record::Seq(items) => {
            Record::Seq(items.iter().map(|item| within_prefab(item, held)).collect())
        }
        Record::Map(entries) => Record::Map(
            entries
                .iter()
                .map(|(key, value)| (within_prefab(key, held), within_prefab(value, held)))
                .collect(),
        ),
        Record::Struct { name, fields } => Record::Struct {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(field, value)| (field.clone(), within_prefab(value, held)))
                .collect(),
        },
        Record::TupleStruct { name, fields } => Record::TupleStruct {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|item| within_prefab(item, held))
                .collect(),
        },
        Record::Newtype { name, value } => Record::Newtype {
            name: name.clone(),
            value: Box::new(within_prefab(value, held)),
        },
        Record::Variant {
            enum_name,
            variant,
            payload,
        } => Record::Variant {
            enum_name: enum_name.clone(),
            variant: variant.clone(),
            payload: match payload {
                VariantPayload::Unit => VariantPayload::Unit,
                VariantPayload::Newtype(inner) => {
                    VariantPayload::Newtype(Box::new(within_prefab(inner, held)))
                }
                VariantPayload::Tuple(items) => VariantPayload::Tuple(
                    items.iter().map(|item| within_prefab(item, held)).collect(),
                ),
                VariantPayload::Struct(fields) => VariantPayload::Struct(
                    fields
                        .iter()
                        .map(|(field, value)| (field.clone(), within_prefab(value, held)))
                        .collect(),
                ),
            },
        },
        other => other.clone(),
    }
}

/// Returns the field `name` of a struct value.
fn field_of<'r>(value: &'r Record, name: &str) -> Option<&'r Record> {
    match value {
        Record::Struct { fields, .. }
        | Record::Variant {
            payload: VariantPayload::Struct(fields),
            ..
        } => fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value),
        _ => None,
    }
}

/// Returns the value at `path` in `value`, an enum's payload reached by its variant's name.
fn at<'r>(value: &'r Record, path: &[String]) -> Option<&'r Record> {
    let Some((first, rest)) = path.split_first() else {
        return Some(value);
    };
    match value {
        Record::Some(inner) => at(inner, path),
        Record::Variant {
            variant, payload, ..
        } if variant == first => match payload {
            VariantPayload::Newtype(inner) => at(inner, rest),
            VariantPayload::Struct(fields) => {
                let Some((field, deeper)) = rest.split_first() else {
                    return Some(value);
                };
                let (_, inner) = fields.iter().find(|(name, _)| name == field)?;
                at(inner, deeper)
            }
            _ => rest.is_empty().then_some(value),
        },
        _ => at(field_of(value, first)?, rest),
    }
}

/// Returns `target` with the value `source` holds at `path` written at the same path.
///
/// Where `path` does not lead through `target` (another variant, a field it
/// lacks), the field `path` starts with is written whole.
fn with_field(target: &Record, source: &Record, path: &[String]) -> Record {
    match at(source, path) {
        Some(value) => replaced(target, path, value).unwrap_or_else(|| {
            match path
                .first()
                .and_then(|first| at(source, std::slice::from_ref(first)))
            {
                Some(whole) => {
                    replaced(target, &path[..1], whole).unwrap_or_else(|| source.clone())
                }
                None => source.clone(),
            }
        }),
        None => target.clone(),
    }
}

/// Returns `target` with `value` at `path`, if `path` leads through it.
fn replaced(target: &Record, path: &[String], value: &Record) -> Option<Record> {
    let Some((first, rest)) = path.split_first() else {
        return Some(value.clone());
    };
    let replace_in = |fields: &[(String, Record)]| -> Option<Vec<(String, Record)>> {
        let mut fields = fields.to_vec();
        let slot = fields.iter_mut().find(|(field, _)| field == first)?;
        slot.1 = replaced(&slot.1, rest, value)?;
        Some(fields)
    };
    match target {
        Record::Struct { name, fields } => Some(Record::Struct {
            name: name.clone(),
            fields: replace_in(fields)?,
        }),
        Record::Some(inner) => Some(Record::Some(Box::new(replaced(inner, path, value)?))),
        Record::Variant {
            enum_name,
            variant,
            payload,
        } if variant == first => {
            let payload = match payload {
                VariantPayload::Newtype(inner) => {
                    VariantPayload::Newtype(Box::new(replaced(inner, rest, value)?))
                }
                VariantPayload::Struct(fields) => {
                    let Some((field, deeper)) = rest.split_first() else {
                        return Some(value.clone());
                    };
                    let mut fields = fields.clone();
                    let slot = fields.iter_mut().find(|(name, _)| name == field)?;
                    slot.1 = replaced(&slot.1, deeper, value)?;
                    VariantPayload::Struct(fields)
                }
                _ => return None,
            };
            Some(Record::Variant {
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                payload,
            })
        }
        _ => None,
    }
}

/// Reads a value only to hear whether it holds what only a session holds.
///
/// The value read is dropped: an entity it names is answered with a
/// placeholder no world holds.
struct SessionHeard(bool);

impl ReferenceReader for SessionHeard {
    fn read_entity(&mut self, _: EntityRef) -> Result<EntityId, RecordError> {
        Ok(EntityId {
            index: u32::MAX,
            generation: u32::MAX,
        })
    }

    fn read_session_only(&mut self) {
        self.0 = true;
    }
}
