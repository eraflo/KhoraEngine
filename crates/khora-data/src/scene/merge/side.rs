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

//! One of the records merged, read by entity.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::sheet_parts::Parts;
use super::value::same_held;
use crate::scene::load::pages::{component, components_of, Components};
use crate::scene::record::SharedRecord;
use crate::scene::scene_record::{ImprintRecord, SceneRecord};
use crate::scene::sheet::{named_by, PARENT};

/// What an entity of a scene is made of.
#[derive(Clone, Copy)]
pub(super) enum Body<'r> {
    /// Its own components.
    Plain(&'r Components<'r>),
    /// The root of an imprint: a link, and what differs from the stamp.
    Imprint(&'r ImprintRecord),
}

impl Body<'_> {
    /// Returns whether both are made of the same.
    pub(super) fn is(self, other: Body<'_>) -> bool {
        match (self, other) {
            (Body::Plain(a), Body::Plain(b)) => {
                let is_there = |(name, value): &(&str, &SharedRecord)| {
                    same_held(Some(value), component(b, name).map(|it| &**it))
                };
                a.len() == b.len() && a.iter().all(is_there)
            }
            (Body::Imprint(a), Body::Imprint(b)) => {
                let (one, other) = (&a.sheet, &b.sheet);
                self.is_but_for_order(Body::Imprint(b))
                    && one.orders == other.orders
                    && one.redeclared == other.redeclared
            }
            _ => false,
        }
    }

    /// Returns whether both are made of the same, the order among siblings aside.
    pub(super) fn is_but_for_order(self, other: Body<'_>) -> bool {
        match (self, other) {
            (Body::Imprint(a), Body::Imprint(b)) => {
                a.stamp == b.stamp && Parts::of(&a.sheet).does_as(&Parts::of(&b.sheet))
            }
            _ => self.is(other),
        }
    }

    /// Returns `self` or `other`, which are made of the same, whichever way `was` was not written.
    ///
    /// One sheet has several forms: an order of its values, a former value kept or not.
    /// With neither the base's, the choice is the same whoever merges.
    pub(super) fn or_as_written(self, other: Self, was: Option<Body<'_>>) -> Self {
        let (Body::Imprint(a), Body::Imprint(b)) = (self, other) else {
            return self;
        };
        match was {
            _ if a == b => self,
            Some(Body::Imprint(was)) if was == a => other,
            Some(Body::Imprint(was)) if was == b => self,
            _ if format!("{a:?}") <= format!("{b:?}") => self,
            _ => other,
        }
    }
}

/// One of the records merged.
pub(super) struct Side<'r> {
    pub(super) record: &'r SceneRecord,
    listed: HashSet<PersistentId>,
    components: HashMap<PersistentId, Components<'r>>,
    imprints: HashMap<PersistentId, &'r ImprintRecord>,
    /// What each entity hangs from, a member of an imprint, which no list has, included.
    pub(super) parents: HashMap<PersistentId, PersistentId>,
    nothing: Components<'r>,
}

impl<'r> Side<'r> {
    pub(super) fn of(record: &'r SceneRecord) -> Self {
        let components = components_of(record);
        let imprints: HashMap<PersistentId, &ImprintRecord> = record
            .imprints
            .iter()
            .map(|imprint| (imprint.root, imprint))
            .collect();
        let mut parents: HashMap<PersistentId, PersistentId> = components
            .iter()
            .filter_map(|(id, held)| Some((*id, named_by(component(held, PARENT)?)?)))
            .collect();
        let hung = imprints.values();
        parents.extend(hung.filter_map(|imprint| Some((imprint.root, parent_of(imprint)?))));
        Self {
            record,
            listed: record.entities.iter().copied().collect(),
            components,
            imprints,
            parents,
            nothing: Components::new(),
        }
    }

    pub(super) fn holds(&self, id: PersistentId) -> bool {
        self.listed.contains(&id)
    }

    /// Returns what the entity `id` is made of, `None` when the side does not have it.
    pub(super) fn body(&self, id: PersistentId) -> Option<Body<'_>> {
        if !self.holds(id) {
            return None;
        }
        Some(match self.imprints.get(&id) {
            Some(imprint) => Body::Imprint(imprint),
            None => Body::Plain(self.components.get(&id).unwrap_or(&self.nothing)),
        })
    }
}

/// Returns what the root of `imprint` hangs from, as its sheet says.
pub(super) fn parent_of(imprint: &ImprintRecord) -> Option<PersistentId> {
    let sheet = &imprint.sheet;
    let moved = sheet
        .traits
        .iter()
        .filter(|column| column.component == PARENT);
    let moved = moved.flat_map(|column| column.rows.iter().zip(&column.values));
    let mut moved = moved.filter(|(row, _)| **row == imprint.root);
    if let Some((_, parent)) = moved.next() {
        return named_by(parent);
    }
    let added = components_of(&sheet.added);
    named_by(component(added.get(&imprint.root)?, PARENT)?)
}
