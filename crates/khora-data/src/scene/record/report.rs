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

use serde::de::DeserializeOwned;
use serde::Serialize;

use khora_core::ecs::PersistentId;
use khora_core::problems::ProblemSeverity;

use crate::ecs::FieldProblem;

use super::de::read_watched;
use super::recall::Recall;
use super::watch::{Event, Node, Step, Tree};
use super::{to_record, EntityRef, Record, RecordError, ReferenceReader, VariantPayload};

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
            ReportKind::MergeRefused => f.write_str(
                "the save's changes and the scene's cannot hold together; one side was kept whole",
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

/// What a load did to one place in a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReportKind {
    /// The save predates this field; it took its default.
    Defaulted,
    /// The value was dropped, not loaded.
    ///
    /// At a field (its path): the code does not have this field, or it holds
    /// a value of another type. At a whole component (an empty path): the
    /// value lives only in the session that wrote it (a mesh made in code,
    /// see `ComponentRegistration::session_only`), so the file cannot hold it;
    /// the entity loads without that component.
    Dropped,
    /// The save wrote this field, or variant, under an older name.
    Renamed {
        /// The name the save used.
        from: String,
    },
    /// A number was read at another type than it was written, without loss:
    /// a wider one, or a narrower one when the value is exact.
    Widened,
    /// The save holds a component type declared retired; it was skipped.
    Retired,
    /// A component no save keeps was left out.
    ///
    /// On a load: the save holds a component the engine derives or keeps
    /// while running; it was skipped, and is rebuilt. On a save: the value
    /// lives only in this session (a mesh made in code); the entity was saved
    /// without it.
    NotSaved,
    /// A reference named an entity the save does not hold.
    DeadReference,
    /// A game save changed an entity its scene does not have: the scene's
    /// removal wins, and the save's changes to it were dropped.
    RemovedFromScene,
    /// The value was kept as written, but the component's check says the
    /// engine cannot use it (a camera whose near plane sits at its eye).
    Unusable {
        /// What the check says is wrong, naming the value.
        message: String,
    },
    /// The load added nothing: it was prepared for another world, or failed
    /// when prepared again after the world's components changed.
    NotLoaded {
        /// Why it could not.
        reason: String,
    },
    /// The game and the scene both changed the value; the game's was kept.
    ///
    /// An empty path: both gave the entity the component. No component: both
    /// made the entity.
    BothChanged,
    /// The two sides' changes could not hold together, so one was kept whole.
    ///
    /// On a component whose check refuses the two merged: the game's. On a
    /// `Parent` that would close a loop: the scene's.
    MergeRefused,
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
    walk(&tree, 0, record, &canonical, "", &mut entries);
    Ok((value, entries))
}

/// Returns `path` extended by a field or variant name.
fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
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

/// Returns a map key as a path step.
fn key_label(key: &Record) -> String {
    match key {
        Record::I64(v) => format!("[{v}]"),
        Record::U64(v) => format!("[{v}]"),
        Record::Str(v) => format!("[{v:?}]"),
        Record::Char(v) => format!("[{v:?}]"),
        Record::Bool(v) => format!("[{v}]"),
        Record::Variant { variant, .. } => format!("[{variant}]"),
        Record::Entity(EntityRef::Id(id)) => format!("[#{:x}]", id.to_bits()),
        _ => "[?]".to_owned(),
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
    path: &str,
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
            Event::Widened => entries.push(entry(path, ReportKind::Widened)),
            Event::Ignored => entries.push(entry(path, ReportKind::Dropped)),
            Event::Fields(fields) => declared = Some(fields),
            Event::Positional => positional = true,
            Event::Reported(reported) => entries.push(ReportEntry {
                path: match reported.path.as_str() {
                    "" => path.to_owned(),
                    inside => join(path, inside),
                },
                ..reported.clone()
            }),
        }
    }

    if positional {
        walk_positional(tree, here, written, read, path, entries);
        return;
    }

    let fields: Vec<(&str, usize)> = here
        .children
        .iter()
        .filter_map(|(step, child)| match step {
            Step::Field(name) => Some((name.as_str(), *child)),
            _ => None,
        })
        .collect();
    if !fields.is_empty() || declared.is_some() {
        walk_fields(tree, &fields, declared, written, read, path, entries);
    }

    let keyed: Vec<(&Record, usize)> = here
        .children
        .iter()
        .filter_map(|(step, child)| match step {
            Step::Entry(key) => Some((key, *child)),
            _ => None,
        })
        .collect();
    if !keyed.is_empty() {
        walk_entries(tree, &keyed, written, read, path, entries);
    }

    for (step, child) in &here.children {
        match step {
            Step::Index(index) => {
                if let (Some(was), Some(item)) =
                    (elements(written).get(*index), elements(read).get(*index))
                {
                    walk(
                        tree,
                        *child,
                        was,
                        item,
                        &format!("{path}[{index}]"),
                        entries,
                    );
                }
            }
            Step::Variant(name) => {
                walk_variant(tree, *child, name, written, read, path, entries);
            }
            Step::Field(_) | Step::Entry(_) | Step::KeyOf => {}
        }
    }
}

/// Walks a struct the save wrote as a sequence: its elements are its fields in
/// declaration order, and the fields past the last element took defaults.
fn walk_positional(
    tree: &Tree,
    here: &Node,
    written: &Record,
    read: &Record,
    path: &str,
    entries: &mut Vec<ReportEntry>,
) {
    let fields = named(read);
    let items = elements(written);
    let mut count = 0;
    for (step, child) in &here.children {
        if let Step::Index(index) = step {
            count = count.max(index + 1);
            if let (Some(was), Some((name, value))) = (items.get(*index), fields.get(*index)) {
                walk(tree, *child, was, value, &join(path, name), entries);
            }
        }
    }
    for (name, _) in fields.iter().skip(count) {
        entries.push(entry(&join(path, name), ReportKind::Defaulted));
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
    keyed: &[(&Record, usize)],
    written: &Record,
    read: &Record,
    path: &str,
    entries: &mut Vec<ReportEntry>,
) {
    let written_value = |key: &Record| match written {
        Record::Map(pairs) => pairs.iter().find(|(known, _)| known == key).map(|(_, v)| v),
        _ => None,
    };
    let read_entries: &[(Record, Record)] = match read {
        Record::Map(read_entries) => read_entries,
        _ => &[],
    };
    let mut used = vec![false; read_entries.len()];
    let mut unmatched = Vec::new();
    for &(key, child) in keyed {
        let here = format!("{path}{}", key_label(key));
        let found = read_entries
            .iter()
            .enumerate()
            .position(|(index, (known, _))| !used[index] && same_key(known, key));
        match found {
            Some(index) => {
                used[index] = true;
                if let Some(was) = written_value(key) {
                    walk(tree, child, was, &read_entries[index].1, &here, entries);
                }
            }
            None => unmatched.push((key, here, child)),
        }
    }
    let mut free = (0..read_entries.len()).filter(|index| !used[*index]);
    for (key, here, child) in unmatched {
        match (free.next(), written_value(key)) {
            (Some(index), Some(was)) => {
                walk(tree, child, was, &read_entries[index].1, &here, entries);
            }
            (Some(_), None) => {}
            (None, _) => entries.push(entry(&here, ReportKind::Dropped)),
        }
    }
}

/// Walks a variant the save wrote as `written`, read as whatever `read` holds.
fn walk_variant(
    tree: &Tree,
    child: usize,
    written_name: &str,
    written: &Record,
    read: &Record,
    path: &str,
    entries: &mut Vec<ReportEntry>,
) {
    // What the variant carried in the save, in whichever form it was written.
    let carried: Record = match written {
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Unit => Record::Unit,
            VariantPayload::Newtype(inner) => (**inner).clone(),
            VariantPayload::Tuple(items) => Record::Seq(items.clone()),
            VariantPayload::Struct(fields) => Record::Struct {
                name: String::new(),
                fields: fields.clone(),
            },
        },
        Record::Map(pairs) if pairs.len() == 1 => pairs[0].1.clone(),
        _ => Record::Unit,
    };
    let (name, payload) = match read {
        Record::Variant {
            variant, payload, ..
        } => (variant.as_str(), Some(payload)),
        // A unit variant a self-describing format wrote as its name.
        Record::Str(name) => (name.as_str(), None),
        _ => return,
    };
    let here = join(path, name);
    if written_name != name {
        entries.push(entry(
            &here,
            ReportKind::Renamed {
                from: written_name.to_owned(),
            },
        ));
    }
    match payload {
        Some(VariantPayload::Newtype(inner)) => {
            walk(tree, child, &carried, inner, &here, entries);
        }
        Some(VariantPayload::Unit) | None => {
            walk(tree, child, &carried, &Record::Unit, &here, entries);
        }
        Some(_) => walk(tree, child, &carried, read, &here, entries),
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
    written: &[(&str, usize)],
    declared: Option<&'static [&'static str]>,
    saved: &Record,
    read: &Record,
    path: &str,
    entries: &mut Vec<ReportEntry>,
) {
    let saved_fields = named(saved);
    let saved_value = |name: &str| {
        saved_fields
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    };
    let read_fields = named(read);
    let current: Vec<&str> = read_fields.iter().map(|(name, _)| *name).collect();
    let ignored = |node: usize| {
        tree.nodes
            .get(node)
            .is_some_and(|node| node.events.iter().any(|e| matches!(e, Event::Ignored)))
    };

    let mut filled: Vec<&str> = Vec::new();
    let mut through_alias: Vec<(&str, usize)> = Vec::new();
    for &(name, node) in written {
        if ignored(node) {
            entries.push(entry(&join(path, name), ReportKind::Dropped));
        } else if current.contains(&name) {
            filled.push(name);
        } else {
            through_alias.push((name, node));
        }
    }

    // A name read that pairs with no field the value still names has nothing
    // to be reported against, and lost nothing the reader did not note.
    let mut renamed: Vec<(&str, &str, usize)> = Vec::new();
    if let Some(declared) = declared {
        for (alias, node) in through_alias {
            if let Some(field) =
                owner_of(alias, saved_value(alias), declared, &read_fields, &filled)
            {
                filled.push(field);
                renamed.push((field, alias, node));
            }
        }
    }

    for (name, value) in &read_fields {
        let here = join(path, name);
        if let Some((_, alias, node)) = renamed.iter().find(|(field, _, _)| field == name) {
            entries.push(entry(
                &here,
                ReportKind::Renamed {
                    from: (*alias).to_owned(),
                },
            ));
            if let Some(was) = saved_value(alias) {
                walk(tree, *node, was, value, &here, entries);
            }
        } else if let Some((_, node)) = written.iter().find(|(written, _)| written == name) {
            if let Some(was) = saved_value(name) {
                walk(tree, *node, was, value, &here, entries);
            }
        } else if declared.is_some() && !filled.contains(name) {
            entries.push(entry(&here, ReportKind::Defaulted));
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
    written: Option<&Record>,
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
            let resembling = written
                .and_then(|written| several.iter().find(|(_, value)| resembles(written, value)));
            Some(resembling.unwrap_or(&several[0]).0)
        }
    }
}
