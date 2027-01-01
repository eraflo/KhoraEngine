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

//! A sheet: how a world differs from the level below it, as records.

mod child_order;
mod compose;
mod difference;
mod hierarchy;
mod leaf_path;
mod leaves;
mod merging;
mod names_today;
mod parts;
mod reading;
mod redeclared;
mod removed_components;
mod rules;
mod script_columns;
mod side;
mod tolerance;
mod trait_column;

pub use super::record::Digest;
pub(super) use child_order::{place, placed_among, places};
pub use child_order::{ChildOrder, Placed};
pub(super) use compose::{about, is_broken, parent_to, refuse, same_components, Apart};
pub(super) use hierarchy::{children_of, listed, named_by, undo_loops, Children, PARENT};
pub use leaf_path::{LeafPath, LeafStep};
pub use leaves::steps_to_leaf;
pub(super) use leaves::{bare, carries_a_rule, leaf_mut, walk};
pub(super) use merging::Merging;
pub(super) use names_today::{default_of, path_today};
pub(super) use reading::unknown;
pub use redeclared::Redeclared;
pub use removed_components::RemovedComponents;
pub(super) use rules::Rules;
pub(super) use side::WorldSide;
pub use trait_column::TraitColumn;

use std::collections::HashSet;

use khora_core::ecs::PersistentId;
use serde::{Deserialize, Serialize};

use super::declared::DeclaredRecord;
use super::record::ReportEntry;
use super::scene_record::{is_nothing, plain_record, SceneRecord};

/// How a world differs from the level it was laid over, by value, entity and place.
///
/// Taken by [`between`](Self::between), laid over a level that may have moved
/// since by [`over`](Self::over). Holds no world: a sheet is records. A file
/// holds only the parts that are not empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sheet {
    /// The values that differ from the level's, one column per component and leaf.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub traits: Vec<TraitColumn>,
    /// The entities the sheet makes, with every component they have.
    #[serde(deserialize_with = "plain_record", skip_serializing_if = "is_nothing")]
    pub drawn: SceneRecord,
    /// The components the sheet puts on entities of the level, whole.
    #[serde(deserialize_with = "plain_record", skip_serializing_if = "is_nothing")]
    pub added: SceneRecord,
    /// The components taken off entities of the level, by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<RemovedComponents>,
    /// The entities of the level that are gone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub erased: Vec<PersistentId>,
    /// The children placed otherwise than in the level, by parent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub orders: Vec<ChildOrder>,
    /// The checked components [`traits`](Self::traits) touches, whole, for a merge the check refuses.
    #[serde(deserialize_with = "plain_record", skip_serializing_if = "is_nothing")]
    pub witnesses: SceneRecord,
    /// The declarations, sorted by name, of the run-time-declared components
    /// [`traits`](Self::traits) name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declared: Vec<DeclaredRecord>,
    /// The components a script declared again since the level was saved, sorted by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub redeclared: Vec<Redeclared>,
}

impl Sheet {
    /// Returns whether the sheet holds no difference.
    pub fn is_empty(&self) -> bool {
        // Not `witnesses`, `declared` nor `redeclared`: they only tell how to read the rest.
        self.traits.is_empty()
            && self.drawn.entities.is_empty()
            && self.added.entities.is_empty()
            && self.removed.is_empty()
            && self.erased.is_empty()
            && self.orders.is_empty()
    }

    /// Returns whether a file leaves the sheet out: it holds nothing at all.
    pub(super) fn is_left_out(&self) -> bool {
        self.is_empty() && is_nothing(&self.witnesses)
    }

    /// Notes which components the sheet declares otherwise than `level`, the declarations
    /// of the level's file, and how it declares them.
    pub(super) fn note_redeclared(&mut self, level: &[DeclaredRecord]) {
        self.redeclared.clear();
        for was in level {
            let Some(now) = self.declaration(&was.name) else {
                continue;
            };
            let below = Redeclared::digest(was);
            if Redeclared::digest(now) == below {
                continue;
            }
            if !self.declared.iter().any(|one| one.name == was.name) {
                let now = now.clone();
                self.declared.push(now);
            }
            self.redeclared.push(Redeclared {
                component: was.name.clone(),
                below,
            });
        }
        self.declared.sort_by(|a, b| a.name.cmp(&b.name));
        self.redeclared
            .sort_by(|a, b| a.component.cmp(&b.component));
    }

    /// Returns the sheet's declarations of what `level` declares as it did when the sheet
    /// was taken: the world the sheet was taken in read the level under them.
    ///
    /// The others are of components the level was saved again with since.
    fn standing_over(&self, level: &[DeclaredRecord]) -> Vec<DeclaredRecord> {
        let stands = |declared: &&DeclaredRecord| {
            let today = level.iter().find(|one| one.name == declared.name);
            let today = today.map(Redeclared::digest);
            let mut noted = self.redeclared.iter();
            let noted = noted.find(|one| one.component == declared.name);
            today.is_some_and(|today| match noted {
                Some(noted) => today == noted.below,
                None => today == Redeclared::digest(declared),
            })
        };
        self.declared.iter().filter(stands).cloned().collect()
    }

    /// Returns how the sheet declares the component `name`, if a part of it holds one.
    fn declaration(&self, name: &str) -> Option<&DeclaredRecord> {
        let parts = [&self.drawn, &self.added, &self.witnesses];
        let parts = parts.into_iter().flat_map(|part| &part.declared);
        let mut declared = self.declared.iter().chain(parts);
        declared.find(|declared| declared.name == name)
    }

    /// Checks that no record the sheet holds links to a stamp.
    ///
    /// A file could otherwise nest links inside links without end.
    ///
    /// # Errors
    /// The part that links to one.
    pub(super) fn check_links(&self) -> Result<(), String> {
        let parts = [
            ("drawn", &self.drawn),
            ("added", &self.added),
            ("witnesses", &self.witnesses),
        ];
        match parts.iter().find(|(_, part)| !part.imprints.is_empty()) {
            Some((part, _)) => Err(format!("the `{part}` part of a sheet links to a stamp")),
            None => Ok(()),
        }
    }

    /// Forgets that the components `left_out` names were taken off: they were not.
    ///
    /// They hold what only the session holds, which no file can: the level's
    /// own comes back in their place.
    pub(super) fn leave_in_place(&mut self, left_out: &[ReportEntry]) {
        if left_out.is_empty() || self.removed.is_empty() {
            return;
        }
        let left_out: HashSet<(Option<PersistentId>, Option<&str>)> = left_out
            .iter()
            .map(|entry| (entry.entity, entry.component.as_deref()))
            .collect();
        for removed in &mut self.removed {
            let entity = Some(removed.entity);
            removed
                .components
                .retain(|name| !left_out.contains(&(entity, Some(name.as_str()))));
        }
        self.removed
            .retain(|removed| !removed.components.is_empty());
    }
}

#[cfg(test)]
pub(super) mod tests;
