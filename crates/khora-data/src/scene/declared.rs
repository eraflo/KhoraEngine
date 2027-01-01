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

//! Components declared while the engine runs, described by the file that holds them.
//!
//! See the book: concepts/serialization.md, "How components serialize".

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use khora_core::ecs::entity::EntityId;
use khora_core::merge::MergeRule;
use khora_core::script::{ErgonType, ScriptValue};

use super::component_registration::{registration_named, Kept, StagedComponent};
use super::load_catalog::LoadCatalog;
use super::record::{
    from_record, to_record, EntityRef, Record, RecordError, ReferenceReader, ReferenceWriter,
    ReportEntry, ReportKind,
};
use super::scene_record::PageRecord;
use super::staged_declared::StagedDeclared;
use crate::ecs::{
    AnyVec, ComponentKey, ComponentProvenance, ComponentVTable, FieldKind, PackedField,
    PackedLayout, RuntimeComponentDecl, SemanticDomain, World,
};

/// Every field kind, as a file names it.
const KINDS: [(FieldKind, &str); 10] = [
    (FieldKind::Bool, "Bool"),
    (FieldKind::Int, "Int"),
    (FieldKind::Float, "Float"),
    (FieldKind::Vec2, "Vec2"),
    (FieldKind::Vec3, "Vec3"),
    (FieldKind::Vec4, "Vec4"),
    (FieldKind::Quat, "Quat"),
    (FieldKind::Color, "Color"),
    (FieldKind::Entity, "Entity"),
    (FieldKind::Value, "Value"),
];

/// Every merge rule, as a file names it.
const MERGES: [(MergeRule, &str); 4] = [
    (MergeRule::Keep, "Keep"),
    (MergeRule::Relative, "Relative"),
    (MergeRule::Highest, "Highest"),
    (MergeRule::List, "List"),
];

/// An entity no world holds: what a default naming an entity reads as.
const NO_ENTITY: EntityId = EntityId {
    index: u32::MAX,
    generation: u32::MAX,
};

/// A declared component, as a file describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredRecord {
    /// Its name.
    pub name: String,
    /// The domain whose pages hold it.
    pub domain: SemanticDomain,
    /// Its fields, in declaration order.
    pub fields: Vec<DeclaredFieldRecord>,
    /// Whether a game save keeps it although a scene does not: a behavior's state companion.
    ///
    /// Absent from the file, it reads as `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resumable: bool,
}

impl DeclaredRecord {
    /// Returns a declaration true of the cells saved under this one and under `older`.
    ///
    /// The fields only `older` has come after its own. One the two give different types is
    /// of any type: each cell says what it holds.
    pub(super) fn with_fields_of(&self, older: &DeclaredRecord) -> DeclaredRecord {
        let mut joined = self.clone();
        for field in &older.fields {
            let Some(own) = joined.fields.iter_mut().find(|own| own.name == field.name) else {
                joined.fields.push(field.clone());
                continue;
            };
            if own.kind != field.kind {
                own.kind = FieldKind::Value;
            }
            if own.ty != field.ty {
                own.ty = None;
            }
        }
        joined
    }

    /// Returns this declaration, each field `other` has too merging as it does there.
    pub(super) fn merged_as(&self, other: &DeclaredRecord) -> DeclaredRecord {
        let mut joined = self.clone();
        for own in &mut joined.fields {
            if let Some(field) = other.field(&own.name) {
                own.merge = field.merge;
            }
        }
        joined
    }

    /// Returns its field named `name`.
    pub(super) fn field(&self, name: &str) -> Option<&DeclaredFieldRecord> {
        self.fields.iter().find(|field| field.name == name)
    }
}

/// One field of a [`DeclaredRecord`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredFieldRecord {
    /// Its name.
    pub name: String,
    /// What it holds.
    pub kind: FieldKind,
    /// Its Ergon type, where its declaration gave one: what tells apart two
    /// values of one kind (a `string?` and an `int?`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ty: Option<ErgonType>,
    /// How it merges when a save and its level both moved it, where its script says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeRule>,
    /// What a new row starts with, written as a value of the field is.
    pub default: Record,
}

/// Returns the declaration a file holds for `vtable`'s component, when it is one
/// declared while the engine runs.
pub(super) fn declaration_of(vtable: &ComponentVTable) -> Option<DeclaredRecord> {
    let layout = vtable.columns.packed()?;
    Some(declaration(
        &vtable.name,
        vtable.domain,
        layout,
        vtable.resumable,
    ))
}

/// Returns the declaration of the component `name`, kept in `domain`, whose rows
/// `layout` lays out.
pub(super) fn declaration(
    name: &str,
    domain: SemanticDomain,
    layout: &PackedLayout,
    resumable: bool,
) -> DeclaredRecord {
    DeclaredRecord {
        name: name.to_string(),
        domain,
        fields: layout
            .fields()
            .iter()
            .enumerate()
            .map(|(slot, field)| DeclaredFieldRecord {
                name: field.name.clone(),
                kind: field.kind,
                ty: layout.ty(slot).cloned(),
                merge: layout.merge(slot),
                // An entity a default names is no entity of the file.
                default: encode(&field.default, &mut Outside).unwrap_or(Record::Unit),
            })
            .collect(),
        resumable,
    }
}

/// Returns the declarations among `pool` that `pages` hold, sorted by name.
///
/// Of two declarations of one name, the later in `pool`, the newer record's, is kept,
/// with the fields the other alone has: cells saved under either keep them all.
pub(crate) fn described<'a>(
    pages: &[PageRecord],
    pool: impl IntoIterator<Item = &'a DeclaredRecord>,
) -> Vec<DeclaredRecord> {
    let mut by_name: BTreeMap<&str, DeclaredRecord> = BTreeMap::new();
    for declared in pool {
        let joined = match by_name.remove(declared.name.as_str()) {
            Some(older) => declared.with_fields_of(&older),
            None => declared.clone(),
        };
        by_name.insert(&declared.name, joined);
    }
    if by_name.is_empty() {
        return Vec::new();
    }
    let used: BTreeSet<&str> = pages
        .iter()
        .flat_map(|page| page.components.iter().map(String::as_str))
        .collect();
    by_name
        .into_iter()
        .filter(|(name, _)| used.contains(name))
        .map(|(_, declared)| declared)
        .collect()
}

/// Writes `declared` as one value, for a format that writes a record's parts
/// itself: `{ name, domain, fields: [{ name, kind, default }] }`.
pub(crate) fn declaration_to_record(declared: &DeclaredRecord) -> Record {
    let text = |value: &str| Record::Str(value.to_owned());
    let mut record = Record::Struct {
        name: "Declared".to_owned(),
        fields: vec![
            ("name".to_owned(), text(&declared.name)),
            ("domain".to_owned(), text(declared.domain.name())),
            (
                "fields".to_owned(),
                Record::Seq(
                    declared
                        .fields
                        .iter()
                        .map(|field| {
                            let ty = field.ty.as_ref();
                            let ty = ty.map_or(Record::None, |ty| text(&ty.signature()));
                            let mut parts = vec![
                                ("name".to_owned(), text(&field.name)),
                                ("kind".to_owned(), text(kind_name(field.kind))),
                                ("ty".to_owned(), ty),
                                ("default".to_owned(), field.default.clone()),
                            ];
                            let merge = field.merge.map(merge_name);
                            parts.extend(merge.map(|rule| ("merge".to_owned(), text(rule))));
                            Record::Struct {
                                name: "Field".to_owned(),
                                fields: parts,
                            }
                        })
                        .collect(),
                ),
            ),
        ],
    };
    if declared.resumable {
        if let Record::Struct { fields, .. } = &mut record {
            fields.push(("resumable".to_owned(), Record::Bool(true)));
        }
    }
    record
}

/// Returns the declaration [`declaration_to_record`] wrote.
pub(crate) fn declaration_from_record(record: &Record) -> Result<DeclaredRecord, String> {
    fn part<'r>(record: &'r Record, name: &str) -> Result<&'r Record, String> {
        let Record::Struct { fields, .. } = record else {
            return Err("a declaration that is not a struct".to_owned());
        };
        fields
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value)
            .ok_or_else(|| format!("a declaration with no `{name}`"))
    }
    fn text<'r>(record: &'r Record, name: &str) -> Result<&'r str, String> {
        match part(record, name)? {
            Record::Str(value) => Ok(value),
            _ => Err(format!("a declaration's `{name}` that is not text")),
        }
    }
    let domain = text(record, "domain")?;
    let Record::Seq(fields) = part(record, "fields")? else {
        return Err("a declaration's fields that are not a list".to_owned());
    };
    Ok(DeclaredRecord {
        name: text(record, "name")?.to_owned(),
        domain: SemanticDomain::from_name(domain)
            .ok_or_else(|| format!("`{domain}` is not a domain"))?,
        fields: fields
            .iter()
            .map(|field| {
                let kind = text(field, "kind")?;
                let ty = match part(field, "ty")? {
                    Record::None => None,
                    Record::Str(ty) => Some(ErgonType::read(ty)?),
                    _ => return Err("a field type that is not text".to_owned()),
                };
                Ok(DeclaredFieldRecord {
                    name: text(field, "name")?.to_owned(),
                    kind: kind_named(kind)
                        .ok_or_else(|| format!("`{kind}` is not a field kind"))?,
                    ty,
                    // Written only when given, as `resumable` is.
                    merge: match record_part(field, "merge") {
                        Some(Record::Str(rule)) => Some(
                            merge_named(rule)
                                .ok_or_else(|| format!("`{rule}` is no merge rule"))?,
                        ),
                        _ => None,
                    },
                    default: part(field, "default")?.clone(),
                })
            })
            .collect::<Result<_, String>>()?,
        // Written only when true, so a file without resumable components is unchanged.
        resumable: matches!(record_part(record, "resumable"), Some(Record::Bool(true))),
    })
}

/// Returns the part `name` of a declaration's record, when it has one.
fn record_part<'r>(record: &'r Record, name: &str) -> Option<&'r Record> {
    let Record::Struct { fields, .. } = record else {
        return None;
    };
    fields
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value)
}

fn merge_name(rule: MergeRule) -> &'static str {
    let mut names = MERGES.iter();
    let named = names.find(|(known, _)| *known == rule);
    named.map_or("Keep", |(_, name)| name)
}

fn merge_named(name: &str) -> Option<MergeRule> {
    let mut names = MERGES.iter();
    names
        .find(|(_, known)| *known == name)
        .map(|(rule, _)| *rule)
}

pub(crate) fn kind_name(kind: FieldKind) -> &'static str {
    KINDS
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or("Value", |(_, name)| name)
}

pub(crate) fn kind_named(name: &str) -> Option<FieldKind> {
    KINDS
        .iter()
        .find(|(_, known)| *known == name)
        .map(|(kind, _)| *kind)
}

/// Returns the declaration of every saved component `world` declares while it runs,
/// sorted by name: what a record is read under to compare it with `world`.
pub(crate) fn declarations_of(world: &World) -> Vec<DeclaredRecord> {
    let mut declared: Vec<DeclaredRecord> = world
        .components()
        .iter()
        .filter(|vtable| is_saved_declared(vtable, Kept::Game))
        .filter_map(declaration_of)
        .collect();
    declared.sort_by(|a, b| a.name.cmp(&b.name));
    declared
}

/// Registers in `world` every one of `declared` it does not have: a scratch
/// world a record is read into under those declarations rather than its own.
pub(crate) fn register_all(world: &mut World, declared: &[DeclaredRecord]) {
    for each in declared {
        let Ok(load) = plan(&world.load_catalog(), each) else {
            continue;
        };
        if let Some(register) = load.register {
            let _ = world.register_runtime_component(register);
        }
    }
}

/// Returns whether a document `kept` keeps `vtable`'s component, one declared while the engine
/// runs.
pub(super) fn is_saved_declared(vtable: &ComponentVTable, kept: Kept) -> bool {
    vtable.rust.is_none()
        && (vtable.provenance.is_copied_on_duplicate() || (kept == Kept::Game && vtable.resumable))
}

/// Writes row `row` of a declared component's `column` as a record: its fields by
/// name.
pub(super) fn write_value(
    vtable: &ComponentVTable,
    column: &dyn AnyVec,
    row: usize,
    references: &mut dyn ReferenceWriter,
) -> Result<Record, RecordError> {
    let layout = vtable
        .columns
        .packed()
        .ok_or_else(|| RecordError("not a declared component".to_owned()))?;
    let fields = layout
        .fields()
        .iter()
        .enumerate()
        .map(|(slot, field)| {
            let value = vtable
                .columns
                .read_field(column, row, slot)
                .unwrap_or_else(|| field.default.clone());
            Ok((field.name.clone(), encode(&value, references)?))
        })
        .collect::<Result<_, RecordError>>()?;
    Ok(Record::Struct {
        name: vtable.name.to_string(),
        fields,
    })
}

/// Encodes `value` as a cell writes it: the tagged script value, its entities
/// through `references`.
fn encode(
    value: &ScriptValue,
    references: &mut dyn ReferenceWriter,
) -> Result<Record, RecordError> {
    to_record(value, references)
}

/// Returns the script value a cell holds.
fn decode(
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<ScriptValue, RecordError> {
    from_record::<ScriptValue>(record, references)
}

/// How a load reads one declared component: onto the declaration the world
/// has, or onto the file's, registered when the load commits.
#[derive(Debug)]
pub(crate) struct DeclaredLoad {
    /// The component's name.
    pub(crate) name: Arc<str>,
    /// Its key, the same in every world.
    pub(crate) key: ComponentKey,
    /// The fields rows are built with, as the load plans them.
    layout: Arc<PackedLayout>,
    /// The file's fields, in its declaration's order: what a snapshot's
    /// positional row holds.
    file_fields: Vec<String>,
    /// Per field of the file, in the same order, the Ergon type the file gives
    /// it, where known: what each value is read from.
    file_types: Vec<Option<ErgonType>>,
    /// The declaration to register when the world has none.
    pub(crate) register: Option<RuntimeComponentDecl>,
    /// Whether it is runtime state a game save keeps and a scene does not.
    pub(crate) resumable: bool,
}

impl DeclaredLoad {
    /// Reads one row of the component from `record`: a struct, or the map a
    /// format that writes no struct names reads it back as.
    pub(crate) fn stage_record(
        &self,
        record: &Record,
        references: &mut dyn ReferenceReader,
    ) -> Result<StagedComponent, RecordError> {
        let mut values = Vec::new();
        let mut read = |field: &str, value: &Record| -> Result<(), RecordError> {
            let value = decode(value, references)
                .map_err(|error| RecordError(format!("`{field}`: {error}")))?;
            values.push((field.to_owned(), value));
            Ok(())
        };
        match record {
            Record::Struct { fields, .. } => {
                for (field, value) in fields {
                    read(field, value)?;
                }
            }
            Record::Map(entries) => {
                for (field, value) in entries {
                    let Record::Str(field) = field else {
                        return Err(RecordError(
                            "a field named by something not text".to_owned(),
                        ));
                    };
                    read(field, value)?;
                }
            }
            Record::Unit | Record::UnitStruct { .. } => {}
            _ => return Err(RecordError("not a component's fields".to_owned())),
        }
        Ok(self.staged(values))
    }

    /// Stages one row of the component from its fields' values, in the file's
    /// declaration order — what a snapshot holds.
    pub(crate) fn stage_values(&self, values: Vec<ScriptValue>) -> StagedComponent {
        let named = self.file_fields.iter().cloned().zip(values).collect();
        self.staged(named)
    }

    /// Reads a row of `values` by field name onto the planned fields, with what it adapted.
    ///
    /// A missing field takes its default, and a value no field takes is
    /// dropped. Each other value is read as [`PackedLayout::fit_from`] reads
    /// it from the file's type, the rule a relayout keeps too; one it refuses
    /// is reported `Dropped` and the field keeps its default.
    fn staged(&self, values: Vec<(String, ScriptValue)>) -> StagedComponent {
        let mut report: Vec<ReportEntry> = Vec::new();
        let entry = |report: &mut Vec<ReportEntry>, path: &str, kind: ReportKind| {
            report.push(ReportEntry {
                entity: None,
                component: Some(self.name.to_string()),
                path: path.to_owned(),
                kind,
            });
        };
        let mut kept = Vec::with_capacity(values.len());
        for (field, value) in values {
            let Some(slot) = self.layout.slot_of(&field) else {
                entry(&mut report, &field, ReportKind::Dropped);
                continue;
            };
            let from = self
                .file_fields
                .iter()
                .position(|name| *name == field)
                .and_then(|at| self.file_types.get(at)?.as_ref());
            match self.layout.fit_from(slot, &value, from) {
                Ok((value, widened)) => {
                    if widened {
                        entry(&mut report, &field, ReportKind::Widened);
                    }
                    kept.push((field, value));
                }
                Err(_) => entry(&mut report, &field, ReportKind::Dropped),
            }
        }
        for field in self.layout.fields() {
            if !kept.iter().any(|(name, _)| *name == field.name)
                && !report.iter().any(|done| done.path == field.name)
            {
                entry(&mut report, &field.name, ReportKind::Defaulted);
            }
        }
        StagedComponent {
            component: Box::new(StagedDeclared {
                key: self.key,
                values: kept,
            }),
            report,
        }
    }
}

/// Plans reading the file's `declared` component into `world`.
///
/// # Errors
///
/// When its name is a Rust component's, or the declaration does not read.
pub(crate) fn plan(world: &LoadCatalog, declared: &DeclaredRecord) -> Result<DeclaredLoad, String> {
    let name = declared.name.as_str();
    let fields = declared
        .fields
        .iter()
        .map(|field| {
            let default = decode(&field.default, &mut Nowhere)
                .map_err(|error| format!("the default of `{name}.{}`: {error}", field.name))?;
            Ok(PackedField {
                name: field.name.clone(),
                kind: field.kind,
                default,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let types = declared
        .fields
        .iter()
        .map(|field| field.ty.clone())
        .collect();
    let mut load = plan_fields(
        world,
        name,
        declared.domain,
        fields,
        types,
        declared.resumable,
    )?;
    if let Some(register) = &mut load.register {
        let merges = declared.fields.iter().map(|field| field.merge).collect();
        register.layout = register.layout.clone().with_merges(merges);
    }
    Ok(load)
}

/// Plans reading into `world` a declared component the file describes.
///
/// It has `fields` of `types` (each where known), stored in `file_domain`;
/// `resumable` marks runtime state a game save resumes from.
///
/// # Errors
///
/// When its name is a Rust component's.
pub(crate) fn plan_fields(
    world: &LoadCatalog,
    name: &str,
    file_domain: SemanticDomain,
    fields: Vec<PackedField>,
    types: Vec<Option<ErgonType>>,
    resumable: bool,
) -> Result<DeclaredLoad, String> {
    let refused = || {
        format!("the file declares `{name}`, a name an engine component has: a file cannot redeclare it")
    };
    if registration_named(name).is_some() {
        return Err(refused());
    }
    if world.names_rust(name) {
        return Err(refused());
    }
    let live = world
        .declared(name)
        .map(|declared| (Arc::clone(&declared.layout), declared.resumable));
    let file_fields = fields.iter().map(|field| field.name.clone()).collect();
    let file_types = types.clone();
    let (layout, register, resumable) = match live {
        Some((layout, live_resumable)) => (layout, None, live_resumable),
        None => {
            let provenance = if resumable {
                ComponentProvenance::Runtime
            } else {
                ComponentProvenance::Authored
            };
            let mut layout = typed_layout(fields, types)
                .map_err(|error| format!("the file's declaration of `{name}`: {error:?}"))?;
            // Read as the world it registers in will keep it: an engine-written
            // component's non-finite numbers are values, not damage.
            layout.kept_for(provenance);
            let register = RuntimeComponentDecl {
                name: name.to_owned(),
                domain: file_domain,
                provenance,
                resumable,
                layout: layout.clone(),
            };
            (Arc::new(layout), Some(register), resumable)
        }
    };
    Ok(DeclaredLoad {
        name: Arc::from(name),
        key: ComponentKey::named(name),
        layout,
        file_fields,
        file_types,
        register,
        resumable,
    })
}

/// Builds a layout of `fields`, each of its type in `types` where one is known.
fn typed_layout(
    fields: Vec<PackedField>,
    types: Vec<Option<ErgonType>>,
) -> Result<PackedLayout, crate::ecs::LayoutError> {
    PackedLayout::with_types(fields, types)
}

/// Writes every entity as one outside the file: what a declaration's default
/// names is no entity a load could bring.
struct Outside;

impl ReferenceWriter for Outside {
    fn write_entity(&mut self, _: EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

/// Reads every entity as [`NO_ENTITY`]: what a default naming an entity is
/// read as wherever a file holds one.
pub(crate) fn nowhere() -> impl ReferenceReader {
    Nowhere
}

/// Reads every entity as [`NO_ENTITY`] — read before any world is touched,
/// so a refused load reserves nothing.
struct Nowhere;

impl ReferenceReader for Nowhere {
    fn read_entity(&mut self, _: EntityRef) -> Result<EntityId, RecordError> {
        Ok(NO_ENTITY)
    }
}
