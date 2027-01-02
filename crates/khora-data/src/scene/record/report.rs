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

//! What reading a save adapted, entry by entry, named as the code names it today.
//!
//! See the book: concepts/serialization.md, "Why records".

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde::Serialize;

use khora_core::ecs::PersistentId;
use khora_core::problems::ProblemSeverity;

use crate::ecs::FieldProblem;

use super::de::read_watched;
use super::recall::Recall;
use super::report_kind::ReportKind;
use super::report_path::{join, re_keyed, Path};
use super::watch::{Event, Step, Tree};
use super::{to_record, Record, RecordError, ReferenceReader, VariantPayload};

/// Everything a load adapted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadReport {
    /// One entry per adaptation, in the order they were found.
    pub entries: Vec<ReportEntry>,
}

impl LoadReport {
    /// Returns whether the load read everything exactly as written.
    pub fn is_clean(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One thing a load adapted.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReportEntry {
    /// The entity it happened on, when there is one.
    pub entity: Option<PersistentId>,
    /// The component it happened in, by name, when there is one.
    pub component: Option<String>,
    /// Where inside the value: `translation.x`, `lights[2]`, `Perspective.fov`.
    pub path: String,
    /// What happened there.
    pub kind: ReportKind,
}

impl ReportEntry {
    /// Returns the entry with every entity it names, in its path too, re-keyed through `map`.
    pub(in crate::scene) fn re_keyed(&self, map: &HashMap<PersistentId, PersistentId>) -> Self {
        Self {
            entity: self.entity.map(|id| map.get(&id).copied().unwrap_or(id)),
            path: re_keyed(&self.path, map),
            ..self.clone()
        }
    }
}

impl std::fmt::Display for ReportEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let place = self.path.as_str();
        match &self.kind {
            ReportKind::Defaulted => write!(f, "`{place}` was not saved; it took its default")?,
            // A whole component: its value names what only its session held.
            ReportKind::Dropped if place.is_empty() => f.write_str(
                "a value only the session that wrote it could hold was dropped, not loaded",
            )?,
            ReportKind::Dropped => {
                write!(f, "`{place}` is no longer a field; its value was dropped")?
            }
            ReportKind::Renamed { from } => {
                write!(f, "`{place}` was read from its old name `{from}`")?
            }
            ReportKind::Widened => {
                write!(f, "`{place}` was read at another number type, without loss")?
            }
            ReportKind::Retired => f.write_str("a retired component was skipped")?,
            ReportKind::NotSaved => f.write_str("a component no save keeps was left out")?,
            ReportKind::DeadReference => {
                write!(f, "`{place}` named an entity the save does not hold")?
            }
            ReportKind::RemovedFromScene => f.write_str(
                "the save changed an entity the scene no longer has; its changes were dropped",
            )?,
            ReportKind::Unusable { message } => write!(f, "`{place}` is unusable: {message}")?,
            ReportKind::NotLoaded { reason } => write!(f, "nothing was loaded: {reason}")?,
            ReportKind::BothChanged if self.entity.is_some() && self.component.is_none() => {
                f.write_str("the save and the scene both made this entity; the save's was kept")?
            }
            // A whole component: both sides gave the entity one.
            ReportKind::BothChanged if place.is_empty() => f.write_str(
                "the save and the scene both gave the entity this component; the save's was kept",
            )?,
            ReportKind::BothChanged => write!(
                f,
                "`{place}` was changed by the save and by the scene; the save's value was kept"
            )?,
            ReportKind::WrittenWhole { reason } => {
                write!(f, "written whole, not as a link to its stamp: {reason}")?
            }
            ReportKind::MergeRefused => f.write_str(
                "the save's changes and the scene's cannot hold together; one side was kept whole",
            )?,
            ReportKind::Directed { directive } if place.is_empty() => {
                write!(f, "changed by the studio's directive \"{directive}\"")?
            }
            ReportKind::Directed { directive } => write!(
                f,
                "`{place}` was changed by the studio's directive \"{directive}\""
            )?,
            ReportKind::DirectiveUnmet { directive, reason } if directive.is_empty() => {
                write!(f, "the studio's directives were not applied: {reason}")?
            }
            ReportKind::DirectiveUnmet { directive, reason } => write!(
                f,
                "the studio's directive \"{directive}\" was not applied: {reason}"
            )?,
        }
        if let Some(component) = &self.component {
            write!(f, " (component {component}")?;
            if let Some(entity) = self.entity {
                write!(f, ", entity {:#x}", entity.to_bits())?;
            }
            f.write_str(")")?;
        } else if let Some(entity) = self.entity {
            write!(f, " (entity {:#x})", entity.to_bits())?;
        }
        Ok(())
    }
}

/// Returns one [`ReportKind::Unusable`] entry per `Error` a component's check found.
///
/// A `Warning` is no entry: the value is usable. Each entry's `path` is the
/// problem's `field`; the caller fills in the entity and the component, as
/// for [`resolve`].
pub fn unusable_entries(problems: Vec<FieldProblem>) -> Vec<ReportEntry> {
    problems
        .into_iter()
        .filter(|problem| problem.severity == ProblemSeverity::Error)
        .map(|problem| {
            entry(
                problem.field,
                ReportKind::Unusable {
                    message: problem.message,
                },
            )
        })
        .collect()
}

/// Reads a `T` from `record` and says what the read adapted.
///
/// The entries carry paths only; the caller knows the entity and the
/// component and fills them in. The value is written again to name what the
/// read adapted, and `references` is told of every value it holds that only
/// a session can hold ([`ReferenceReader::read_session_only`]).
///
/// # Errors
///
/// As [`from_record`](super::from_record); and when the value read cannot be written
/// back as a record.
pub fn resolve<T: Serialize + DeserializeOwned>(
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<(T, Vec<ReportEntry>), RecordError> {
    let mut tree = Tree::new();
    let mut recalled = Recall::new(references);
    let value: T = read_watched(record, &mut recalled, &mut tree)?;
    // The value written again gives the names the code uses today — what the
    // report speaks in. Its entities are written back as the references the
    // save used for them, so an entity keying a map still finds its entry.
    let canonical = to_record(&value, &mut recalled)?;
    let mut entries = Vec::new();
    // Written again as it was, a value has nothing to report but what the reader noted.
    if tree.is_noted() || *record != canonical {
        walk(&tree, 0, record, &canonical, &Path::Root, &mut entries);
    }
    Ok((value, entries))
}

fn entry(path: &str, kind: ReportKind) -> ReportEntry {
    ReportEntry {
        entity: None,
        component: None,
        path: path.to_owned(),
        kind,
    }
}

/// Returns the value itself, past the optional and newtype wrappers the reader went
/// through without a step of its own.
fn unwrapped(mut record: &Record) -> &Record {
    loop {
        match record {
            Record::Some(inner) | Record::Newtype { value: inner, .. } => record = inner,
            _ => return record,
        }
    }
}

/// Returns the named fields of a struct, of a struct variant's payload, or of a map
/// keyed by strings.
fn named(record: &Record) -> Vec<(&str, &Record)> {
    match record {
        Record::Struct { fields, .. }
        | Record::Variant {
            payload: VariantPayload::Struct(fields),
            ..
        } => fields
            .iter()
            .map(|(name, value)| (name.as_str(), value))
            .collect(),
        Record::Map(entries) => entries
            .iter()
            .filter_map(|(key, value)| match key {
                Record::Str(name) => Some((name.as_str(), value)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Returns the field `index` of a value [`named`] tells the fields of, `None` past the last
/// or for an entry of a map keyed by something else.
fn field_at(record: &Record, index: usize) -> Option<(&str, &Record)> {
    match record {
        Record::Struct { fields, .. }
        | Record::Variant {
            payload: VariantPayload::Struct(fields),
            ..
        } => fields
            .get(index)
            .map(|(name, value)| (name.as_str(), value)),
        Record::Map(entries) => match entries.get(index)? {
            (Record::Str(name), value) => Some((name, value)),
            _ => None,
        },
        _ => None,
    }
}

/// Returns the elements of a sequence, or of a tuple variant's payload.
fn elements(record: &Record) -> &[Record] {
    match record {
        Record::Seq(items)
        | Record::TupleStruct { fields: items, .. }
        | Record::Variant {
            payload: VariantPayload::Tuple(items),
            ..
        } => items,
        _ => &[],
    }
}

/// Returns whether a value the save wrote resembles one the read produced.
///
/// Numbers compare across widths, fields only one side has are ignored, and
/// references compare by kind.
fn resembles(written: &Record, read: &Record) -> bool {
    let written = unwrapped(written);
    let read = unwrapped(read);
    let number = |record: &Record| match *record {
        Record::I64(v) => Some(v as f64),
        Record::U64(v) => Some(v as f64),
        Record::F32(v) => Some(f64::from(v)),
        Record::F64(v) | Record::Decimal(v) => Some(v),
        _ => None,
    };
    if let (Some(a), Some(b)) = (number(written), number(read)) {
        return a == b || (a.is_nan() && b.is_nan());
    }
    match (written, read) {
        (Record::Entity(_), Record::Entity(_)) | (Record::Asset(_), Record::Asset(_)) => true,
        (Record::Variant { variant: a, .. }, Record::Variant { variant: b, .. }) => a == b,
        _ => {
            let (a, b) = (elements(written), elements(read));
            if !a.is_empty() || !b.is_empty() {
                return a.len() == b.len() && a.iter().zip(b).all(|(a, b)| resembles(a, b));
            }
            let (a, b) = (named(written), named(read));
            if !a.is_empty() || !b.is_empty() {
                return a.iter().all(|(name, value)| {
                    b.iter()
                        .find(|(other, _)| other == name)
                        .is_none_or(|(_, other)| resembles(value, other))
                });
            }
            written == read
        }
    }
}

/// Returns whether two map keys name the same entry, numbers by value.
fn same_key(a: &Record, b: &Record) -> bool {
    let number = |record: &Record| match *record {
        Record::I64(v) => Some(i128::from(v)),
        Record::U64(v) => Some(i128::from(v)),
        _ => None,
    };
    match (number(a), number(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Reports what the read noted at `node`, naming places by `read`, the value
/// it produced written again.
///
/// `written` is what the save held there: the tree mirrors it step for step.
fn walk(
    tree: &Tree,
    node: usize,
    written: &Record,
    read: &Record,
    path: &Path<'_>,
    entries: &mut Vec<ReportEntry>,
) {
    let Some(here) = tree.nodes.get(node) else {
        return;
    };
    let written = unwrapped(written);
    let read = unwrapped(read);

    let mut declared: Option<&'static [&'static str]> = None;
    let mut positional = false;
    for event in &here.events {
        match event {
            Event::Widened => entries.push(entry(&path.text(), ReportKind::Widened)),
            Event::Ignored => entries.push(entry(&path.text(), ReportKind::Dropped)),
            Event::Fields(fields) => declared = Some(fields),
            Event::Positional => positional = true,
            Event::Reported(reported) => entries.push(ReportEntry {
                path: match reported.path.as_str() {
                    "" => path.text(),
                    inside => join(&path.text(), inside),
                },
                ..(**reported).clone()
            }),
        }
    }

    if positional {
        walk_positional(tree, node, written, read, path, entries);
        return;
    }

    let fields: Vec<(&str, &Record, usize)> = tree
        .children(node)
        .filter_map(|(step, child)| match step {
            Step::Field(index) => {
                let (name, value) = field_at(written, index)?;
                Some((name, value, child))
            }
            _ => None,
        })
        .collect();
    if !fields.is_empty() || declared.is_some() {
        walk_fields(tree, &fields, declared, read, path, entries);
    }

    let keyed: Vec<(&Record, &Record, usize)> = tree
        .children(node)
        .filter_map(|(step, child)| match (step, written) {
            (Step::Entry(index), Record::Map(pairs)) => {
                let (key, value) = pairs.get(index)?;
                Some((key, value, child))
            }
            _ => None,
        })
        .collect();
    if !keyed.is_empty() {
        walk_entries(tree, &keyed, read, path, entries);
    }

    for (step, child) in tree.children(node) {
        match step {
            Step::Index(index) => {
                if let (Some(was), Some(item)) =
                    (elements(written).get(index), elements(read).get(index))
                {
                    walk(tree, child, was, item, &Path::Index(path, index), entries);
                }
            }
            Step::Variant => walk_variant(tree, child, written, read, path, entries),
            Step::Field(_) | Step::Entry(_) | Step::KeyOf => {}
        }
    }
}

/// Walks a struct the save wrote as a sequence: its elements are its fields in
/// declaration order, and the fields past the last element took defaults.
fn walk_positional(
    tree: &Tree,
    node: usize,
    written: &Record,
    read: &Record,
    path: &Path<'_>,
    entries: &mut Vec<ReportEntry>,
) {
    let fields = named(read);
    let items = elements(written);
    let mut count = 0;
    for (step, child) in tree.children(node) {
        if let Step::Index(index) = step {
            count = count.max(index + 1);
            if let (Some(was), Some((name, value))) = (items.get(index), fields.get(index)) {
                walk(tree, child, was, value, &Path::Field(path, name), entries);
            }
        }
    }
    for (name, _) in fields.iter().skip(count) {
        entries.push(entry(
            &Path::Field(path, name).text(),
            ReportKind::Defaulted,
        ));
    }
}

/// Walks the entries of a map keyed by something other than names.
///
/// An entry whose key reads back as written is paired with it directly. A
/// key the read adapted — a renamed variant, say — equals no key
/// written back, so the entries left over on both sides are paired in turn;
/// and a written entry left with no counterpart was merged into another by
/// that adaptation, its value lost.
fn walk_entries(
    tree: &Tree,
    keyed: &[(&Record, &Record, usize)],
    read: &Record,
    path: &Path<'_>,
    entries: &mut Vec<ReportEntry>,
) {
    let read_entries: &[(Record, Record)] = match read {
        Record::Map(read_entries) => read_entries,
        _ => &[],
    };
    let mut used = vec![false; read_entries.len()];
    let mut unmatched = Vec::new();
    for &(key, was, child) in keyed {
        let here = Path::Entry(path, key);
        let found = read_entries
            .iter()
            .enumerate()
            .position(|(index, (known, _))| !used[index] && same_key(known, key));
        match found {
            Some(index) => {
                used[index] = true;
                walk(tree, child, was, &read_entries[index].1, &here, entries);
            }
            None => unmatched.push((was, here, child)),
        }
    }
    let mut free = (0..read_entries.len()).filter(|index| !used[*index]);
    for (was, here, child) in unmatched {
        match free.next() {
            Some(index) => walk(tree, child, was, &read_entries[index].1, &here, entries),
            None => entries.push(entry(&here.text(), ReportKind::Dropped)),
        }
    }
}

/// Walks a variant the save wrote as `written`, read as whatever `read` holds.
fn walk_variant(
    tree: &Tree,
    child: usize,
    written: &Record,
    read: &Record,
    path: &Path<'_>,
    entries: &mut Vec<ReportEntry>,
) {
    // What the variant carried in the save, in whichever form it was written.
    let (written_name, carried) = match written {
        Record::Variant {
            variant, payload, ..
        } => {
            let carried = match payload {
                VariantPayload::Unit => &Record::Unit,
                VariantPayload::Newtype(inner) => inner,
                VariantPayload::Tuple(_) | VariantPayload::Struct(_) => written,
            };
            (variant.as_str(), carried)
        }
        Record::Map(pairs) => match pairs.as_slice() {
            [(Record::Str(name), value)] => (name.as_str(), value),
            _ => return,
        },
        Record::Str(name) => (name.as_str(), &Record::Unit),
        _ => return,
    };
    let (name, payload) = match read {
        Record::Variant {
            variant, payload, ..
        } => (variant.as_str(), Some(payload)),
        // A unit variant a self-describing format wrote as its name.
        Record::Str(name) => (name.as_str(), None),
        _ => return,
    };
    let here = Path::Field(path, name);
    if written_name != name {
        entries.push(entry(
            &here.text(),
            ReportKind::Renamed {
                from: written_name.to_owned(),
            },
        ));
    }
    match payload {
        Some(VariantPayload::Newtype(inner)) => {
            walk(tree, child, carried, inner, &here, entries);
        }
        Some(VariantPayload::Unit) | None => {
            walk(tree, child, carried, &Record::Unit, &here, entries);
        }
        Some(_) => walk(tree, child, carried, read, &here, entries),
    }
}

/// Walks the fields the save held at a struct, against the fields the value has.
///
/// A field the save held and the code skipped was dropped (the reader noted
/// it). A field read under a name the value does not use was read through an
/// alias: it is paired with the value's field it belongs to. A field of the
/// value nothing in the save filled was defaulted — said only where the reader
/// read a struct, since a map has no fields to miss.
fn walk_fields(
    tree: &Tree,
    written: &[(&str, &Record, usize)],
    declared: Option<&'static [&'static str]>,
    read: &Record,
    path: &Path<'_>,
    entries: &mut Vec<ReportEntry>,
) {
    let read_fields = named(read);
    let has = |name: &str| read_fields.iter().any(|(known, _)| *known == name);
    let ignored = |node: usize| {
        tree.nodes
            .get(node)
            .is_some_and(|node| node.events.iter().any(|e| matches!(e, Event::Ignored)))
    };

    let mut filled: Vec<&str> = Vec::new();
    let mut through_alias = Vec::new();
    for &(name, was, node) in written {
        if ignored(node) {
            entries.push(entry(&Path::Field(path, name).text(), ReportKind::Dropped));
        } else if has(name) {
            filled.push(name);
        } else {
            through_alias.push((name, was, node));
        }
    }

    // A name read that pairs with no field the value still names has nothing
    // to be reported against, and lost nothing the reader did not note.
    let mut renamed = Vec::new();
    if let Some(declared) = declared {
        for (alias, was, node) in through_alias {
            if let Some(field) = owner_of(alias, was, declared, &read_fields, &filled) {
                filled.push(field);
                renamed.push((field, alias, was, node));
            }
        }
    }

    for (name, value) in &read_fields {
        let here = Path::Field(path, name);
        if let Some((_, alias, was, node)) = renamed.iter().find(|(field, ..)| field == name) {
            entries.push(entry(
                &here.text(),
                ReportKind::Renamed {
                    from: (*alias).to_owned(),
                },
            ));
            walk(tree, *node, was, value, &here, entries);
        } else if let Some((_, was, node)) = written.iter().find(|(known, ..)| known == name) {
            walk(tree, *node, was, value, &here, entries);
        } else if declared.is_some() {
            entries.push(entry(&here.text(), ReportKind::Defaulted));
        }
    }
}

/// Returns which of the value's fields `alias` is another name for.
///
/// serde lists a struct's accepted names field by field, in declaration
/// order, each field's own names sorted. So an alias sits between the field
/// names around it and belongs to one of those two: the earlier one if it
/// sorts after it, the later one if it sorts before it. A field whose name
/// is not among the accepted ones at all is read under another name and can
/// own any alias. Where several remain, the one whose value the save's value
/// resembles is the owner.
fn owner_of<'a>(
    alias: &str,
    written: &Record,
    declared: &[&str],
    fields: &[(&'a str, &Record)],
    filled: &[&str],
) -> Option<&'a str> {
    let position = |field: &str| declared.iter().position(|name| *name == field);
    let at = position(alias)?;
    let open = |field: &str| !filled.contains(&field);

    let before = fields
        .iter()
        .filter(|(field, _)| position(field).is_some_and(|p| p < at))
        .max_by_key(|(field, _)| position(field))
        .filter(|(field, _)| alias > *field && open(field));
    let after = fields
        .iter()
        .filter(|(field, _)| position(field).is_some_and(|p| p > at))
        .min_by_key(|(field, _)| position(field))
        .filter(|(field, _)| alias < *field && open(field));
    let elsewhere = fields
        .iter()
        .filter(|(field, _)| position(field).is_none() && open(field));

    let candidates: Vec<&(&'a str, &Record)> =
        before.into_iter().chain(after).chain(elsewhere).collect();
    match candidates.as_slice() {
        [] => None,
        [only] => Some(only.0),
        several => {
            let resembling = several.iter().find(|(_, value)| resembles(written, value));
            Some(resembling.unwrap_or(&several[0]).0)
        }
    }
}
