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

//! The part of a record a reconciliation reads: some components of some entities.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::super::declared::{described, DeclaredRecord};
use super::super::load::pages::{components_of, owned, Pages};
use super::super::record::{same, Record};
use super::super::scene_record::SceneRecord;
use super::super::sheet::{named_by, PARENT};
use crate::scene::load::pages::OwnedComponents;
use crate::scene::record::SharedRecord;

/// Entities in a scene's order, each with components by name.
#[derive(Debug, Clone, Default)]
pub(super) struct Rows(pub(super) Vec<(PersistentId, OwnedComponents)>);

impl Rows {
    /// Returns every entity of `record` with its components.
    pub(super) fn of(record: &SceneRecord) -> Self {
        let held = components_of(record);
        let with = |id: &PersistentId| (*id, held.get(id).map(owned).unwrap_or_default());
        Self(record.entities.iter().map(with).collect())
    }

    /// Returns the rows as a record, its declared components as `declared` describes them.
    pub(super) fn into_record(self, declared: &[DeclaredRecord]) -> SceneRecord {
        let mut pages = Pages::default();
        let mut entities = Vec::with_capacity(self.0.len());
        for (id, components) in self.0 {
            entities.push(id);
            pages.push(id, components);
        }
        SceneRecord {
            declared: described(&pages.pages, declared),
            entities,
            pages: pages.pages,
            imprints: Vec::new(),
        }
    }

    /// Returns whether both hold the same entities, in the same order, with the same values.
    pub(super) fn is_same_as(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|((a, held), (b, known))| {
                a == b
                    && held.len() == known.len()
                    && held.iter().all(|(name, value)| {
                        find(known, name).is_some_and(|other| same(value, other))
                    })
            })
    }

    /// Returns the rows, with all `record` holds of each entity in `whole`.
    pub(super) fn with_whole(&self, whole: &HashSet<PersistentId>, record: &SceneRecord) -> Self {
        let mut rows = self.clone();
        if whole.is_empty() {
            return rows;
        }
        let held = components_of(record);
        for (id, components) in &mut rows.0 {
            if let Some(all) = whole.contains(id).then(|| held.get(id)).flatten() {
                *components = owned(all);
            }
        }
        rows
    }

    /// Returns the rows, the entities `let_go` lists hanging from nothing.
    pub(super) fn without_parents(&self, let_go: &HashSet<PersistentId>) -> Self {
        let mut rows = self.clone();
        for (id, components) in &mut rows.0 {
            if let_go.contains(id) {
                components.retain(|(name, _)| name != PARENT);
            }
        }
        rows
    }

    /// Returns those of `lost` that `is_kept`, and hang from another of `lost` that is not.
    pub(super) fn hanging_from(
        &self,
        lost: &[PersistentId],
        is_kept: impl Fn(PersistentId) -> bool,
    ) -> Vec<PersistentId> {
        let lost: HashSet<PersistentId> = lost.iter().copied().collect();
        let rows = self.0.iter().filter(|(id, components)| {
            let parent = parent_of(components);
            lost.contains(id)
                && is_kept(*id)
                && parent.is_some_and(|parent| lost.contains(&parent) && !is_kept(parent))
        });
        rows.map(|(id, _)| *id).collect()
    }

    /// Returns the components of each entity.
    pub(super) fn by_entity(&self) -> HashMap<PersistentId, &[(String, SharedRecord)]> {
        self.0
            .iter()
            .map(|(id, components)| (*id, components.as_slice()))
            .collect()
    }
}

/// Returns the component `name` among `components`.
pub(super) fn find<'r>(components: &'r [(String, SharedRecord)], name: &str) -> Option<&'r Record> {
    components
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| &**value)
}

/// Returns the entity the `Parent` among `components` names.
pub(super) fn parent_of(components: &[(String, SharedRecord)]) -> Option<PersistentId> {
    named_by(find(components, PARENT)?)
}
