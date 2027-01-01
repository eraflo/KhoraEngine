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

//! What two sides declare of the components scripts declare, merged field by field.

use std::collections::BTreeSet;

use crate::scene::declared::{declaration_to_record, DeclaredFieldRecord, DeclaredRecord};
use crate::scene::declared_cells::default_of;
use crate::scene::record::{Digest, Record};
use crate::scene::scene_record::{PageRecord, SceneRecord};
use crate::scene::sheet::{LeafStep, Sheet};

/// A field both sides declared apart.
pub(super) struct ApartField {
    pub(super) component: String,
    /// Its name; empty when it is the component's domain.
    pub(super) name: String,
    /// Whether ours' declaration is kept, else ours has none and theirs' is.
    pub(super) is_ours: bool,
    /// Whether the two give it one form and only merge it by two rules: its values all read.
    pub(super) is_rule: bool,
}

impl ApartField {
    /// Takes the field's values out of `record`, declared another way than the one kept.
    pub(super) fn take_out_of(&self, record: &mut SceneRecord) {
        let sheets = record.imprints.iter_mut().map(|imprint| &mut imprint.sheet);
        let mut pages: Vec<&mut PageRecord> = record.pages.iter_mut().collect();
        for sheet in sheets {
            let first = LeafStep::Field(self.name.clone());
            sheet.traits.retain(|column| {
                column.component != self.component || column.path.0.first() != Some(&first)
            });
            let parts = [&mut sheet.drawn, &mut sheet.added, &mut sheet.witnesses];
            pages.extend(parts.into_iter().flat_map(|part| &mut part.pages));
        }
        for page in pages {
            let columns = page.components.iter().zip(&mut page.columns);
            let columns = columns.filter(|(name, _)| **name == self.component);
            for cell in columns.flat_map(|(_, column)| column) {
                match &mut **cell {
                    Record::Struct { fields, .. } => {
                        fields.retain(|(name, _)| *name != self.name);
                    }
                    Record::Map(entries) => {
                        let is_it = |name: &Record| *name == Record::Str(self.name.clone());
                        entries.retain(|(name, _)| !is_it(name));
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Returns the declarations the merged record is read under, sorted by name, and what the
/// two sides declared apart.
///
/// A side that does not hold a component says nothing of it.
pub(super) fn declarations(
    base: &SceneRecord,
    ours: &SceneRecord,
    theirs: &SceneRecord,
) -> (Vec<DeclaredRecord>, Vec<ApartField>) {
    let (base, ours, theirs) = (all_of(base), all_of(ours), all_of(theirs));
    let mut said = Vec::new();
    let names: BTreeSet<&str> = [&base, &ours, &theirs]
        .into_iter()
        .flatten()
        .map(|one| one.name.as_str())
        .collect();
    let of =
        |side: &[DeclaredRecord], name: &str| side.iter().find(|one| one.name == name).cloned();
    let merged = names.into_iter().filter_map(|name| {
        let (Some(our), Some(their)) = (of(&ours, name), of(&theirs, name)) else {
            // The base's own value still reads, though neither side holds one.
            let known = of(&ours, name).or_else(|| of(&theirs, name));
            return known.or_else(|| of(&base, name));
        };
        Some(merge_declared(
            of(&base, name).as_ref(),
            &our,
            &their,
            &mut said,
        ))
    });
    let merged = merged.collect();
    (merged, said)
}

fn merge_declared(
    was: Option<&DeclaredRecord>,
    our: &DeclaredRecord,
    their: &DeclaredRecord,
    said: &mut Vec<ApartField>,
) -> DeclaredRecord {
    if our == their || was == Some(their) {
        return our.clone();
    }
    if was == Some(our) {
        return their.clone();
    }
    let digest = |side| Digest::of(&declaration_to_record(side));
    let (first, second) = if digest(our) <= digest(their) {
        (our, their)
    } else {
        (their, our)
    };
    let mut fields: Vec<DeclaredFieldRecord> = Vec::new();
    for field in first.fields.iter().chain(&second.fields) {
        let name = field.name.as_str();
        if fields.iter().any(|known| known.name == name) {
            continue;
        }
        let sides = [was, Some(our), Some(their)].map(|side| side?.field(name));
        let [was_rule, our_rule, their_rule] = sides.map(|field| field?.merge);
        let sides = sides.map(|field| {
            let merge = None;
            field
                .cloned()
                .map(|field| DeclaredFieldRecord { merge, ..field })
        });
        let [was, our, their] = &sides;
        let is_settled = our == their || was == their || was == our;
        let kept = if is_settled && was == our {
            their
        } else if is_settled {
            our
        } else {
            said.push(ApartField {
                component: first.name.clone(),
                name: name.to_owned(),
                is_ours: our.is_some(),
                is_rule: false,
            });
            if our.is_some() {
                our
            } else {
                their
            }
        };
        let is_ours = our.is_some() && (their.is_none() || was_rule != our_rule);
        let is_rule_apart =
            our_rule != their_rule && was_rule != our_rule && was_rule != their_rule;
        if is_settled && is_rule_apart && our.is_some() && their.is_some() {
            said.push(ApartField {
                component: first.name.clone(),
                name: name.to_owned(),
                is_ours: true,
                is_rule: true,
            });
        }
        let merge = if is_ours { our_rule } else { their_rule };
        let kept = kept
            .clone()
            .map(|kept| DeclaredFieldRecord { merge, ..kept });
        fields.extend(kept);
    }
    let is_domain_ours = was.is_none_or(|was| was.domain != our.domain);
    let is_resumable = match was {
        Some(was) if was.resumable == our.resumable => their.resumable,
        Some(_) => our.resumable,
        None => our.resumable || their.resumable,
    };
    if is_domain_ours
        && our.domain != their.domain
        && was.is_none_or(|was| was.domain != their.domain)
    {
        said.push(ApartField {
            component: first.name.clone(),
            name: String::new(),
            is_ours: true,
            is_rule: false,
        });
    }
    DeclaredRecord {
        name: first.name.clone(),
        domain: if is_domain_ours { our } else { their }.domain,
        fields,
        resumable: is_resumable,
    }
}

/// Merges what each side says by name. One that says nothing leaves the other's.
pub(super) fn merge_named<T: Clone + PartialEq>(
    base: &[T],
    ours: &[T],
    theirs: &[T],
    name: impl Fn(&T) -> &str,
    digest: impl Fn(&T) -> Digest,
) -> Vec<T> {
    let of = |side: &[T], wanted: &str| side.iter().find(|one| name(one) == wanted).cloned();
    let names: BTreeSet<&str> = ours.iter().chain(theirs).map(&name).collect();
    names
        .into_iter()
        .filter_map(|wanted| {
            let (Some(our), Some(their)) = (of(ours, wanted), of(theirs, wanted)) else {
                return of(ours, wanted).or_else(|| of(theirs, wanted));
            };
            let was = of(base, wanted);
            let is_ours = if was.as_ref() == Some(&our) {
                false
            } else {
                was.as_ref() == Some(&their) || digest(&our) <= digest(&their)
            };
            Some(if is_ours { our } else { their })
        })
        .collect()
}

/// Returns each declaration `record` holds, its own before those of its imprints' sheets,
/// their defaults as every encoding gives them.
pub(super) fn all_of(record: &SceneRecord) -> Vec<DeclaredRecord> {
    let of_sheet = |sheet: &'_ Sheet| {
        let parts = [&sheet.drawn, &sheet.added, &sheet.witnesses];
        let parts = parts.into_iter().flat_map(|part| part.declared.clone());
        let declared: Vec<DeclaredRecord> = sheet.declared.iter().cloned().chain(parts).collect();
        declared
    };
    let of_sheets = record.imprints.iter();
    let of_sheets = of_sheets.flat_map(|imprint| of_sheet(&imprint.sheet));
    let mut all: Vec<DeclaredRecord> = record.declared.iter().cloned().chain(of_sheets).collect();
    for field in all.iter_mut().flat_map(|declared| &mut declared.fields) {
        field.default = default_of(field);
    }
    all
}
