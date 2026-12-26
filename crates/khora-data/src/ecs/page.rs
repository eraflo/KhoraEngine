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

use std::collections::hash_map::ValuesMut;

use khora_core::ecs::entity::EntityId;

use crate::ecs::component_key::{KeyMap, KeySet};
use crate::ecs::{ColumnMap, ColumnTicks, ComponentKey, SemanticDomain, Tick};

pub use super::any_vec::AnyVec;
pub use super::page_index::PageIndex;

/// The rows of the entities that share one signature in one domain: one column per component.
///
/// See the book: concepts/ecs.md, "Pages".
pub struct ComponentPage {
    /// The semantic domain of every component of the signature.
    pub(crate) domain: SemanticDomain,

    /// Each component's column, by its own [`ComponentKey`].
    pub(crate) columns: ColumnMap,

    /// The entity of each row: `entities[i]` owns row `i` of every column.
    pub(crate) entities: Vec<EntityId>,

    /// The page's signature: its component keys, sorted so it is canonical.
    pub(crate) keys: Vec<ComponentKey>,

    /// Each column's ticks, under the column's own key.
    pub(crate) ticks: TickMap,

    /// ω — moves on whenever a row changes place, never for a value written.
    pub(crate) order: u64,

    /// Whether a migration left a dead row here since the last compaction.
    ///
    /// Without one, every row is live.
    pub(crate) has_orphans: bool,
}

impl ComponentPage {
    /// Adds an entity to this page's entity list, and a tick per column for its row.
    ///
    /// The row's values were pushed first, and checked by
    /// [`misaligned_column`](Self::misaligned_column).
    pub(crate) fn add_entity(
        &mut self,
        entity_id: EntityId,
        observed: &KeySet,
        written_at: impl Fn(ComponentKey) -> Tick,
    ) {
        let rows_before = self.entities.len();
        self.entities.push(entity_id);
        for key in &self.keys {
            self.ticks.entry(*key).or_default().push(
                written_at(*key),
                rows_before,
                observed.contains(key),
            );
        }
    }

    /// Removes row `row_index` from every column, moving the last row into its place.
    ///
    /// The caller updates the metadata of the entity moved from the last row,
    /// and does so first: a component whose drop panics unwinds from here, once
    /// the row has left every column.
    pub(crate) fn swap_remove_row(&mut self, row_index: u32) {
        let row = row_index as usize;
        self.entities.swap_remove(row);
        // The ticks follow their rows; the order moved, no value did.
        for ticks in self.ticks.values_mut() {
            ticks.swap_remove(row);
        }
        self.order += 1;
        RowRemoval {
            columns: self.columns.values_mut(),
            row,
        }
        .run();
    }

    /// Returns a column that did not gain exactly one value past the page's entities.
    ///
    /// `None` once a new row was pushed whole, so its entity can be added.
    pub(crate) fn misaligned_column(&self) -> Option<ComponentKey> {
        let rows = self.entities.len() + 1;
        self.columns
            .iter()
            .find(|(_, column)| column.len() != rows)
            .map(|(key, _)| *key)
    }

    /// Drops the values pushed for a row whose entity was not added.
    pub(crate) fn drop_unfinished_row(&mut self) {
        let rows = self.entities.len();
        for column in self.columns.values_mut() {
            column.truncate(rows);
        }
    }

    /// Returns the number of rows this page stores.
    pub(crate) fn row_count(&self) -> usize {
        self.entities.len()
    }

    /// Gives the column `key` one tick per row, if it keeps none yet (see
    /// [`ColumnTicks::materialize`]).
    pub(crate) fn materialize_row_ticks(&mut self, key: ComponentKey) {
        let row_count = self.entities.len();
        if let Some(ticks) = self.ticks.get_mut(&key) {
            ticks.materialize(row_count);
        }
    }

    /// Returns the ticks of the column `key`, `None` when the page holds no such column.
    pub fn column_ticks(&self, key: ComponentKey) -> Option<&ColumnTicks> {
        self.ticks.get(&key)
    }

    /// Returns ω, the page's order version: it moves whenever a row changes place.
    pub fn order(&self) -> u64 {
        self.order
    }
}

/// A page's column ticks, by key, hashed like its columns.
pub(crate) type TickMap = KeyMap<ColumnTicks>;

/// The removal of one row from the columns not reached yet, finished even when unwinding.
struct RowRemoval<'a> {
    columns: ValuesMut<'a, ComponentKey, Box<dyn AnyVec>>,
    row: usize,
}

impl RowRemoval<'_> {
    fn run(&mut self) {
        for column in self.columns.by_ref() {
            column.swap_remove_any(self.row);
        }
    }
}

impl Drop for RowRemoval<'_> {
    fn drop(&mut self) {
        self.run();
    }
}
