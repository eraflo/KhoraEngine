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

//! The saved forms of an [`AssetRef`] of any kind: a record, a snapshot's
//! bytes, the inspector's JSON.
//!
//! One codec writes them all, whether the reference is a component or a field
//! of one: the component's registration and the reference's serde impls both
//! go through the forms below. A reference to a value made in code tells the
//! save or load under way, whatever holds it: only the session holds it.

use std::marker::PhantomData;

use khora_core::asset::{Asset, AssetUUID};
use khora_core::ecs::entity::EntityId;
use serde::de::{self, Visitor};
use serde::ser;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::no_entities::NoEntities;
use super::snapshot::{local_variant, Snapshot};
use super::snapshot_form::SnapshotForm;
use super::AssetRef;
use crate::assets::SavedLocalSource;
use crate::ecs::component_registry::short_name;
use crate::ecs::{check_all, AnyVec, Component, FieldProblem, World};
use crate::scene::positional::{from_positional, to_positional};
use crate::scene::record::{
    under_variant, unusable_entries, uuid_in, variant_of, OwnRecord, Record, RecordError,
    ReferenceReader, ReferenceWriter, ReportEntry, VariantPayload, ASSET_VARIANT, MADE_VARIANT,
    OWN_RECORD_NAME, SESSION_ONLY_NAME,
};
use crate::scene::{StagedComponent, StagedValue};

/// Writes the reference as a field of a component's saved form, in the form
/// the reference saves itself in.
///
/// A human-readable format (the inspector's JSON) gets the JSON form. Any
/// other gets a newtype named for a value that writes its own record: a
/// record writer takes the record form whole, a positional one the
/// snapshot's form.
impl<A> Serialize for AssetRef<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            return json_of(self)
                .ok_or_else(|| {
                    <S::Error as ser::Error>::custom("an asset reference without a JSON form")
                })?
                .serialize(serializer);
        }
        serializer.serialize_newtype_struct(OWN_RECORD_NAME, &Forms(self))
    }
}

/// Reads the reference back from a field of a component's saved form, in
/// whichever of its forms it was written.
///
/// A human-readable input (the inspector's JSON) holds the JSON form. Any
/// other reads the newtype a value writing its own record is read through: a
/// positional reader holds the snapshot's form, and a record reader hands it
/// one.
impl<'de, A> Deserialize<'de> for AssetRef<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if deserializer.is_human_readable() {
            let json = serde_json::Value::deserialize(deserializer)?;
            return reference_from_json(&json).map_err(<D::Error as de::Error>::custom);
        }
        deserializer.deserialize_newtype_struct(OWN_RECORD_NAME, FormsVisitor(PhantomData))
    }
}

/// Writes row `row` of an `AssetRef<A>` column as a record named `name`.
///
/// # Errors
/// When the reference's local source cannot be written as a record.
pub fn to_record<A>(
    name: &str,
    column: &dyn AnyVec,
    row: usize,
    references: &mut dyn ReferenceWriter,
) -> Result<Record, RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let reference = <AssetRef<A> as Component>::clone_from_column(column, row);
    record_of(&reference, name, references)
}

/// Reads an `AssetRef<A>` back from a record, with what the read adapted.
///
/// A local source's adaptations are reported under its variant's name, and
/// so is what the engine cannot use of it.
///
/// # Errors
/// When the record names no form of the reference, or its form does not read.
pub fn stage<A>(
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<StagedComponent, RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let (reference, mut report) = reference_from_record::<A>(record, references)?;
    report.extend(unusable_entries(problems_of(&reference)));
    Ok(staged(reference, report))
}

/// Writes row `row` of an `AssetRef<A>` column by position, for a snapshot.
///
/// # Errors
/// When the reference's local source cannot be written by position.
pub fn to_snapshot<A>(
    column: &dyn AnyVec,
    row: usize,
    out: &mut Vec<u8>,
    references: &mut dyn ReferenceWriter,
) -> Result<(), RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let reference = <AssetRef<A> as Component>::clone_from_column(column, row);
    let snapshot = Snapshot::of(&reference);
    to_positional(&snapshot, out, references)
}

/// Reads an `AssetRef<A>` back from the bytes a snapshot holds for it.
///
/// # Errors
/// When the bytes hold no reference of this kind, consumed exactly.
pub fn stage_snapshot<A>(
    bytes: &[u8],
    references: &mut dyn ReferenceReader,
) -> Result<StagedComponent, RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let Snapshot(form) = from_positional::<Snapshot<A>>(bytes, references)?;
    let reference = reference_from_snapshot::<A>(form, references)?;
    Ok(staged(reference, Vec::new()))
}

/// Returns the inspector's JSON of `entity`'s `AssetRef<A>`: one key, its form's name.
pub fn to_json<A>(world: &World, entity: EntityId) -> Option<serde_json::Value>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    json_of(world.get::<AssetRef<A>>(entity)?)
}

/// Reads the inspector's JSON back into `entity`'s `AssetRef<A>`, added if missing.
///
/// # Errors
/// When the JSON names no form of the reference, or its form does not read.
pub fn from_json<A>(
    world: &mut World,
    entity: EntityId,
    value: &serde_json::Value,
) -> Result<(), String>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let reference = reference_from_json::<A>(value)?;
    if !world.set_component(entity, reference.clone()) {
        world
            .add_component(entity, reference)
            .map_err(|error| format!("{error:?}"))?;
    }
    Ok(())
}

/// Removes `entity`'s `AssetRef<A>`, leaving its other components.
///
/// # Errors
/// When the entity holds no such reference, with the world's reason.
pub fn remove<A: Asset>(world: &mut World, entity: EntityId) -> Result<(), String> {
    world
        .remove_component::<AssetRef<A>>(entity)
        .map(|_| ())
        .map_err(|error| format!("{error:?}"))
}

/// Returns the record form of `reference`: a variant of the enum `name`.
///
/// A reference to a value made in code tells `references` it holds what only
/// the session holds.
fn record_of<A>(
    reference: &AssetRef<A>,
    name: &str,
    references: &mut dyn ReferenceWriter,
) -> Result<Record, RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let (variant, payload) = match reference {
        AssetRef::Asset(uuid) => (
            ASSET_VARIANT,
            VariantPayload::Newtype(Box::new(Record::Asset(*uuid))),
        ),
        AssetRef::Made(uuid) => {
            references.write_session_only();
            (
                MADE_VARIANT,
                VariantPayload::Newtype(Box::new(Record::Asset(*uuid))),
            )
        }
        AssetRef::Local(source) => (local_variant::<A>(), source.to_payload(references)?),
    };
    Ok(Record::Variant {
        enum_name: name.to_owned(),
        variant: variant.to_owned(),
        payload,
    })
}

/// Returns the reference a record form names, with what reading its local source adapted.
///
/// A reference to a value made in code tells `references` it holds what only
/// a session holds.
fn reference_from_record<A>(
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<(AssetRef<A>, Vec<ReportEntry>), RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let (variant, carried) = variant_of(record)?;
    match variant {
        ASSET_VARIANT => Ok((AssetRef::Asset(uuid_in(&carried)?), Vec::new())),
        MADE_VARIANT => {
            references.read_session_only();
            Ok((AssetRef::Made(uuid_in(&carried)?), Vec::new()))
        }
        local if local == local_variant::<A>() => {
            let (source, report) = A::LocalSource::from_payload(&carried, references)?;
            Ok((AssetRef::Local(source), under_variant(local, report)))
        }
        other => Err(RecordError(format!(
            "no asset reference form `{other}`: one of {:?}",
            Snapshot::<A>::VARIANTS
        ))),
    }
}

/// Returns the reference a snapshot form names.
fn reference_from_snapshot<A>(
    form: SnapshotForm<A::LocalSource>,
    references: &mut dyn ReferenceReader,
) -> Result<AssetRef<A>, RecordError>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    Ok(match form {
        SnapshotForm::Asset(uuid) => AssetRef::Asset(uuid),
        SnapshotForm::Made(uuid) => AssetRef::Made(uuid),
        SnapshotForm::Local(bytes) => {
            AssetRef::Local(A::LocalSource::from_positional(&bytes, references)?)
        }
        SnapshotForm::Source(source) => AssetRef::Local(source),
    })
}

/// Returns the JSON form of `reference`: one key, its form's name; `None`
/// when its local source has no JSON form.
fn json_of<A>(reference: &AssetRef<A>) -> Option<serde_json::Value>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let (variant, value) = match reference {
        AssetRef::Asset(uuid) => (ASSET_VARIANT, serde_json::to_value(uuid).ok()?),
        AssetRef::Made(uuid) => (MADE_VARIANT, serde_json::to_value(uuid).ok()?),
        AssetRef::Local(source) => (local_variant::<A>(), source.to_json()?),
    };
    let mut form = serde_json::Map::new();
    form.insert(variant.to_owned(), value);
    Some(serde_json::Value::Object(form))
}

/// Returns each problem in the local source an `AssetRef<A>` of `world` carries, with its entity.
pub fn check<A>(world: &World) -> Vec<(EntityId, FieldProblem)>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    check_all::<AssetRef<A>>(world, problems_of)
}

/// Returns each problem in the local source `reference` carries: none when it names its asset by uuid.
fn problems_of<A>(reference: &AssetRef<A>) -> Vec<FieldProblem>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    match reference {
        AssetRef::Local(source) => source.problems(),
        AssetRef::Asset(_) | AssetRef::Made(_) => Vec::new(),
    }
}

/// Returns the reference the inspector's JSON `value` names.
fn reference_from_json<A>(value: &serde_json::Value) -> Result<AssetRef<A>, String>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let Some((variant, inner)) = value
        .as_object()
        .filter(|form| form.len() == 1)
        .and_then(|form| form.iter().next())
    else {
        return Err(format!(
            "an asset reference is one key, its form: one of {:?}",
            Snapshot::<A>::VARIANTS
        ));
    };
    let uuid = || serde_json::from_value::<AssetUUID>(inner.clone()).map_err(|e| e.to_string());
    match variant.as_str() {
        ASSET_VARIANT => uuid().map(AssetRef::Asset),
        MADE_VARIANT => uuid().map(AssetRef::Made),
        local if local == local_variant::<A>() => {
            A::LocalSource::from_json(inner).map(AssetRef::Local)
        }
        other => Err(format!("no asset reference form `{other}`")),
    }
}

/// Returns `reference` staged for a load, with what reading it adapted.
fn staged<A: Asset>(reference: AssetRef<A>, report: Vec<ReportEntry>) -> StagedComponent {
    StagedComponent {
        component: Box::new(StagedValue(reference)),
        report,
    }
}

/// A reference written under [`OWN_RECORD_NAME`]: its record when a record
/// writer asks for it, its snapshot's form otherwise.
///
/// The record of a value made in code is wrapped in [`SESSION_ONLY_NAME`], so
/// the record writer tells the save under way.
struct Forms<'a, A: Asset>(&'a AssetRef<A>);

impl<A> Serialize for Forms<'_, A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let custom = <S::Error as ser::Error>::custom;
        if serializer.is_human_readable() {
            let name = short_name(std::any::type_name::<AssetRef<A>>());
            let record = OwnRecord(record_of(self.0, &name, &mut NoEntities).map_err(custom)?);
            if self.0.is_made() {
                return serializer.serialize_newtype_struct(SESSION_ONLY_NAME, &record);
            }
            return record.serialize(serializer);
        }
        Snapshot::of(self.0).serialize(serializer)
    }
}

/// Reads a reference written under [`OWN_RECORD_NAME`]: its snapshot's form,
/// which a record reader hands it as a positional reader does.
struct FormsVisitor<A>(PhantomData<A>);

impl<'de, A> Visitor<'de> for FormsVisitor<A>
where
    A: Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    type Value = AssetRef<A>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an asset reference")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<AssetRef<A>, D::Error> {
        let Snapshot(form) = Snapshot::<A>::deserialize(deserializer)?;
        reference_from_snapshot(form, &mut NoEntities).map_err(<D::Error as de::Error>::custom)
    }
}
