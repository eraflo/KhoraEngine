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

//! The registrations, made at link time through `inventory`, by which a scene
//! saves, loads and inspects every component with no per-type code.
//!
//! See the book: concepts/serialization.md, "How components serialize".

mod index;
mod pending_component;
mod shape_check;
mod staged_component;
mod to_record;

use std::any::TypeId;

use khora_core::ecs::entity::EntityId;

pub(crate) use super::kept::Kept;
use super::record::{Record, RecordError, ReferenceReader, ReferenceWriter};
pub use super::staged_value::StagedValue;
use crate::ecs::{AnyVec, ComponentProvenance, World};
pub use index::{provenance_of, registration_for, registration_named, registration_of};
pub use pending_component::PendingComponent;
pub use shape_check::check_component_shapes;
pub use staged_component::StagedComponent;
pub use to_record::component_to_record;
#[cfg(test)]
pub(crate) use to_record::copy_through_record;

/// Writes a column row positionally: see [`ComponentRegistration::column_to_snapshot`].
pub type ColumnToSnapshotFn =
    fn(&dyn AnyVec, usize, &mut Vec<u8>, &mut dyn ReferenceWriter) -> Result<(), RecordError>;

/// Runs a component's own check over a world: see [`ComponentRegistration::check`].
pub type CheckFn = fn(&World) -> Vec<(EntityId, crate::ecs::FieldProblem)>;

/// The registration of a serializable component type, submitted by `#[derive(Component)]`.
///
/// Saving, loading and the inspector all go through the generated
/// `Serializable<Type>` mirror, so a field tagged `#[component(skip)]` is left
/// out of each.
///
/// A value only this session holds (a reference to a value made in code, at
/// any depth) is met by the record writer and reader, which tell the save or
/// the load under way ([`ReferenceWriter::write_session_only`],
/// [`ReferenceReader::read_session_only`]): a scene or a game save leaves the
/// component out of its entity and reports it
/// [`ReportKind::NotSaved`](super::record::ReportKind::NotSaved); a load from
/// a file drops it; a snapshot, read back in the same session, keeps it.
pub struct ComponentRegistration {
    /// The `TypeId` of the component type.
    pub type_id: TypeId,

    /// What this component looks like from outside Rust: see
    /// [`ComponentShape`](crate::scene::ComponentShape).
    pub shape: crate::scene::ComponentShape,

    /// A human-readable name for the component (e.g., "Camera", "Light").
    pub type_name: &'static str,

    /// Who writes this component — see [`ComponentProvenance`].
    ///
    /// Read wherever the author's data must be told from the engine's, in place
    /// of a list of type names.
    pub provenance: ComponentProvenance,

    /// The names this component had before a rename (`formerly`), read as it.
    ///
    /// A save is always written under the current name.
    pub formerly: &'static [&'static str],

    /// Whether a game save keeps this runtime component so play resumes: `#[component(resumable)]`.
    pub resumable: bool,

    /// Writes row `row` of a page column as a record, entity references through `references`.
    ///
    /// The value is read whole and written by name, so the column's layout
    /// never reaches a file.
    pub column_to_record:
        fn(&dyn AnyVec, usize, &mut dyn ReferenceWriter) -> Result<Record, RecordError>,

    /// Reads the component back from a record, references through `references`.
    ///
    /// Touches no world: returns what the load would add, and what reading adapted.
    pub stage: fn(&Record, &mut dyn ReferenceReader) -> Result<StagedComponent, RecordError>,

    /// Returns the fingerprint of the schema a snapshot writes this component in.
    ///
    /// A snapshot is read only by the schema that wrote it.
    pub schema: fn() -> u64,

    /// Whether the schema was traced in full.
    ///
    /// A component whose schema was not is never written to, nor read from, a
    /// snapshot: no fingerprint tells its versions apart.
    pub schema_complete: fn() -> bool,

    /// Whether a value of the component can name an asset, at any depth, as
    /// its traced schema says.
    ///
    /// A component that can is a holder of asset references: it has an
    /// [`AssetReferenceRegistration`](crate::assets::AssetReferenceRegistration).
    pub names_assets: fn() -> bool,

    /// Where the component's saved form holds asset references, each with the
    /// kind it names, as its traced schema says.
    ///
    /// A component that is itself a reference has one path, of no step.
    pub asset_paths: fn() -> &'static [crate::scene::schema::AssetPath],

    /// The first serde shape of the saved form that only a self-describing
    /// input can read, described for a person; `None` when there is none.
    ///
    /// Such a shape is an internally tagged enum (`#[serde(tag = …)]`), an
    /// untagged enum (`#[serde(untagged)]`) or a flattened field
    /// (`#[serde(flatten)]`), at any depth. The boot refuses a component that
    /// saves one ([`check_component_shapes`]).
    pub unsupported_shape: fn() -> Option<&'static str>,

    /// The first field of the saved form whose value refused every value the
    /// trace answered, described for a person; `None` when there is none.
    ///
    /// The trace stops there, so the schema is not complete.
    pub schema_stopped_at: fn() -> Option<&'static str>,

    /// Writes row `row` of a page column of this component positionally —
    /// no names, its references through `references` — appending to `out`.
    pub column_to_snapshot: ColumnToSnapshotFn,

    /// Reads the component back from the bytes a snapshot holds for it, which
    /// must be consumed exactly, its references through `references`.
    pub stage_snapshot: fn(&[u8], &mut dyn ReferenceReader) -> Result<StagedComponent, RecordError>,

    /// Adds a default instance of this component to the entity.
    pub create_default: fn(&mut World, EntityId) -> Result<(), String>,

    /// Returns a JSON view of the component on `entity`, `None` if the entity lacks it.
    ///
    /// Fields tagged `#[component(skip)]` are left out, as from a saved record.
    pub to_json: fn(&World, EntityId) -> Option<serde_json::Value>,

    /// Applies a JSON value back to the component on `entity`.
    ///
    /// Tolerates a partial update: the value is read against the full mirror.
    pub from_json: fn(&mut World, EntityId, &serde_json::Value) -> Result<(), String>,

    /// Removes this component alone from `entity`, leaving every other in place.
    pub remove: fn(&mut World, EntityId) -> Result<(), String>,

    /// The Ergon type of the field at a slot — the field's position in
    /// [`shape`](Self::shape) — `None` for a field a script cannot reach.
    pub script_type: fn(usize) -> Option<khora_core::script::ErgonType>,
    /// The component's default, as a script reads it — what a script's `Add`
    /// starts from, before its own fields. `None` for one a script cannot read.
    pub script_default: fn() -> Option<khora_core::script::ScriptValue>,
    /// The component's own check (`#[component(check = …)]`), `None` when it declares none.
    ///
    /// Run over a world, it returns each field the engine cannot use, with its
    /// entity. It never rewrites a value.
    pub check: Option<CheckFn>,
}

inventory::collect!(ComponentRegistration);

impl ComponentRegistration {
    /// Returns whether a save holds this component: one an author or a tool wrote,
    /// not one the engine derives or writes while running.
    pub fn is_saved(&self) -> bool {
        self.provenance.is_copied_on_duplicate()
    }

    /// Returns whether a game save keeps this component although a scene does not.
    ///
    /// Declared with `#[component(resumable)]` on state play resumes from.
    pub fn is_resumed(&self) -> bool {
        self.resumable
    }
}
