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

//! Writing what an imprint holds into its stamp: a field, a component, or the whole imprint.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::super::capture::{capture_subtree_in_session, SaveError};
use super::super::component_registration::registration_of;
use super::super::record::{
    EntityRef, Record, RecordError, RecordName, ReferenceReader, ReportEntry, VariantPayload,
};
use super::super::scene_record::SceneRecord;
use super::rekey::remap_value;
use super::{rows_of, LINK, MEMBER};
use crate::ecs::World;
use crate::scene::load::pages::OwnedComponents;
use crate::scene::record::SharedRecord;

/// The fields of a root's `Transform` that place the imprint in its scene
/// rather than describe the stamp: never applied with the whole imprint.
const PLACEMENT: [&str; 2] = ["translation", "rotation"];

/// The rows of a stamp being written over, and the imprint they are taken from.
pub(super) struct Applying<'a> {
    pub(super) world: &'a World,
    /// The imprint's root, in the live world.
    pub(super) root: EntityId,
    /// The stamp's own root.
    pub(super) stamp_root: PersistentId,
    /// The stamp's components, by its own ids: what the apply writes.
    pub(super) rows: HashMap<PersistentId, OwnedComponents>,
    /// The imprint's components by live id, their references in the stamp's ids.
    pub(super) live_rows: HashMap<PersistentId, OwnedComponents>,
    /// Where each member of the live imprint sits in the stamp.
    pub(super) to_local: HashMap<PersistentId, PersistentId>,
    /// The entities of the stamp.
    pub(super) in_stamp: HashSet<PersistentId>,
    /// What the capture of the imprint left out: a value only the session holds is known by it,
    /// since the member holds it and no file can.
    pub(super) left_out: Vec<ReportEntry>,
}

impl Applying<'_> {
    /// Returns the components of `captured`, their references in the stamp's ids.
    ///
    /// A reference to an entity that is no member names none: decided on the live ids, since a
    /// scene entity may share an id with one of the stamp's own.
    pub(super) fn rekeyed(&self, captured: &SceneRecord) -> HashMap<PersistentId, OwnedComponents> {
        let members: HashSet<PersistentId> = self.to_local.keys().copied().collect();
        let mut rows = rows_of(captured);
        for components in rows.values_mut() {
            for (_, value) in components.iter_mut() {
                let held = remap_value(&within_stamp(value, &members), &self.to_local);
                *value = within_stamp(&held, &self.in_stamp).into();
            }
        }
        rows
    }

    /// Writes the field at `path` of `entity`'s `component`, as the imprint holds it.
    ///
    /// # Errors
    /// The entity is no member, or the value is one the stamp cannot hold.
    pub(super) fn field(
        &mut self,
        entity: EntityId,
        component: &str,
        path: &[String],
    ) -> Result<(), SaveError> {
        let (live, local_id) = self.member_of(entity)?;
        // The capture left out a component holding a value only the
        // session holds: it is read again with that value kept, and only
        // what the field writes is refused for holding one.
        let session_held = is_session_only(&self.left_out, live, component);
        let value = if session_held {
            let kept = self.rekeyed(&capture_subtree_in_session(self.world, self.root)?);
            live_component(&kept, live, component)?
        } else {
            live_component(&self.live_rows, live, component)?
        };
        hangs_inside(component, &value)?;
        let target = self.rows.entry(local_id).or_default();
        let written = match target.iter().find(|(name, _)| name == component) {
            Some((_, stamp_value)) => with_field(stamp_value, &value, path),
            None => value,
        };
        if session_held && holds_session_value(component, &written)? {
            return Err(only_in_session(component));
        }
        set_component(target, component, written.into());
        Ok(())
    }

    /// Writes `entity`'s `component` whole, as the imprint holds it.
    ///
    /// # Errors
    /// The entity is no member, or the value is one the stamp cannot hold.
    pub(super) fn component(&mut self, entity: EntityId, component: &str) -> Result<(), SaveError> {
        let (live, local_id) = self.member_of(entity)?;
        if is_session_only(&self.left_out, live, component) {
            return Err(only_in_session(component));
        }
        let value = live_component(&self.live_rows, live, component)?;
        hangs_inside(component, &value)?;
        set_component(
            self.rows.entry(local_id).or_default(),
            component,
            value.into(),
        );
        Ok(())
    }

    /// Writes every value of the imprint; returns the values the stamp could not take.
    pub(super) fn whole(&mut self) -> Vec<ReportEntry> {
        let mut reported = Vec::new();
        for (live, local_id) in &self.to_local {
            // A member the imprint deleted stays the stamp's: a
            // structural difference is the imprint's, not a value.
            let Some(components) = self.live_rows.remove(live) else {
                continue;
            };
            let is_root = *local_id == self.stamp_root;
            let target = self.rows.entry(*local_id).or_default();
            // Where a member hangs is the imprint's structure, not a
            // value: its `Parent` is never written.
            let applied: OwnedComponents = components
                .into_iter()
                .filter(|(name, _)| name != LINK || !is_root)
                .filter(|(name, _)| name != "Parent" && name != MEMBER)
                .collect();
            let keep_placement = target
                .iter()
                .find(|(name, _)| name == "Transform")
                .map(|(_, value)| value.clone());
            // A value only the session holds is not the member's to
            // write: the stamp keeps its own, and the apply says so.
            for entry in self
                .left_out
                .iter()
                .filter(|entry| entry.entity == Some(*live))
            {
                reported.push(entry.clone());
            }
            target.retain(|(name, _)| {
                applied.iter().any(|(kept, _)| kept == name)
                    || name == "Parent"
                    || (is_root && name == "Transform")
                    || is_session_only(&self.left_out, *live, name)
            });
            for (name, mut value) in applied {
                if is_root && name == "Transform" {
                    if let Some(stamp_value) = &keep_placement {
                        for field in PLACEMENT {
                            value = SharedRecord::from(with_field(
                                &value,
                                &field_of(stamp_value, field)
                                    .cloned()
                                    .unwrap_or(Record::Unit),
                                &[field.to_owned()],
                            ));
                        }
                    }
                }
                set_component(target, &name, value);
            }
        }
        reported
    }

    /// Returns the live id of the member `entity`, and its id in the stamp.
    fn member_of(&self, entity: EntityId) -> Result<(PersistentId, PersistentId), SaveError> {
        let live = (self.world.persistent_id(entity)).ok_or(SaveError::NoSuchEntity(entity))?;
        let local = (self.to_local.get(&live).copied())
            .ok_or_else(|| SaveError::Stamp(format!("{entity:?} is not part of the imprint")))?;
        Ok((live, local))
    }
}

/// Returns whether the `component` of the member `live` is one of `left_out`: one only the session holds.
fn is_session_only(left_out: &[ReportEntry], live: PersistentId, component: &str) -> bool {
    left_out
        .iter()
        .any(|entry| entry.entity == Some(live) && entry.component.as_deref() == Some(component))
}

/// Returns the refusal of a `component` no stamp can hold.
fn only_in_session(component: &str) -> SaveError {
    SaveError::Stamp(format!(
        "the member's `{component}` lives only in this session (a value made in code): \
         a stamp cannot hold it"
    ))
}

/// Refuses a `Parent` outside the stamp: the member would hang from nothing in every imprint.
fn hangs_inside(component: &str, value: &Record) -> Result<(), SaveError> {
    if component == "Parent" && names_nothing(value) {
        return Err(SaveError::Stamp(
            "the member hangs from an entity outside its stamp: its parent cannot be applied"
                .to_owned(),
        ));
    }
    Ok(())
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
        SaveError::Stamp(format!(
            "the member's `{component}` does not read back: {error}"
        ))
    })?;
    Ok(heard.0)
}

/// Returns the live value of `component` on the member known as `live`.
fn live_component(
    rows: &HashMap<PersistentId, OwnedComponents>,
    live: PersistentId,
    component: &str,
) -> Result<Record, SaveError> {
    rows.get(&live)
        .and_then(|components| components.iter().find(|(name, _)| name == component))
        .map(|(_, value)| (**value).clone())
        .ok_or_else(|| SaveError::Stamp(format!("the member has no `{component}` to apply")))
}

fn set_component(components: &mut OwnedComponents, name: &str, value: SharedRecord) {
    match components.iter_mut().find(|(known, _)| known == name) {
        Some((_, slot)) => *slot = value,
        None => components.push((name.to_owned(), value)),
    }
}

/// Returns `value` with every reference to an entity outside `held` naming none.
fn within_stamp(value: &Record, held: &HashSet<PersistentId>) -> Record {
    match value {
        Record::Entity(EntityRef::Id(id)) if !held.contains(id) => {
            Record::Entity(EntityRef::Outside)
        }
        Record::Some(inner) => Record::Some(Box::new(within_stamp(inner, held))),
        Record::Seq(items) => {
            Record::Seq(items.iter().map(|item| within_stamp(item, held)).collect())
        }
        Record::Map(entries) => Record::Map(
            entries
                .iter()
                .map(|(key, value)| (within_stamp(key, held), within_stamp(value, held)))
                .collect(),
        ),
        Record::Struct { name, fields } => Record::Struct {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(field, value)| (field.clone(), within_stamp(value, held)))
                .collect(),
        },
        Record::TupleStruct { name, fields } => Record::TupleStruct {
            name: name.clone(),
            fields: fields.iter().map(|item| within_stamp(item, held)).collect(),
        },
        Record::Newtype { name, value } => Record::Newtype {
            name: name.clone(),
            value: Box::new(within_stamp(value, held)),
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
                    VariantPayload::Newtype(Box::new(within_stamp(inner, held)))
                }
                VariantPayload::Tuple(items) => VariantPayload::Tuple(
                    items.iter().map(|item| within_stamp(item, held)).collect(),
                ),
                VariantPayload::Struct(fields) => VariantPayload::Struct(
                    fields
                        .iter()
                        .map(|(field, value)| (field.clone(), within_stamp(value, held)))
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
    let replace_in = |fields: &[(RecordName, Record)]| -> Option<Vec<(RecordName, Record)>> {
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
