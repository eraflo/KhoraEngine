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
use crate::ecs::marker_column::MarkerColumn;
use crate::ecs::page_group::PageGroup;
use crate::ecs::zone_rows::ZoneRows;
use crate::ecs::{
    ColumnMap, ColumnTicks, ComponentKey, ComponentRegistry, PageColumn, SemanticDomain, Tick,
};

pub use super::any_vec::AnyVec;
pub use super::page_index::PageIndex;

/// Rows of entities that share one signature in one domain: one column per component.
///
/// A marker, a component with nothing in it, is not in the signature: each row
/// says for itself which it holds.
/// See the book: concepts/ecs.md, "Pages".
pub struct ComponentPage {
    /// The semantic domain of every component of the signature.
    pub(crate) domain: SemanticDomain,

    /// Whose rows it holds.
    pub(crate) group: PageGroup,

    /// How many of its live rows are of each zone.
    pub(crate) zones: ZoneRows,

    /// Each component's column, by its own [`ComponentKey`].
    pub(crate) columns: ColumnMap,

    /// The entity of each row: `entities[i]` owns row `i` of every column.
    pub(crate) entities: Vec<EntityId>,

    /// The page's signature: the keys of its columns, sorted so it is canonical.
    pub(crate) keys: Vec<ComponentKey>,

    /// The markers a row of the page was ever given, by their key.
    pub(crate) markers: KeyMap<MarkerColumn>,

    /// The ticks of each column and of each marker, under its own key.
    pub(crate) ticks: TickMap,

    /// ω — moves on whenever a row changes place, never for a value written.
    pub(crate) order: u64,

    /// Whether a migration left a dead row here since the last compaction.
    ///
    /// Without one, every row is live.
    pub(crate) has_orphans: bool,
}

impl ComponentPage {
    /// Adds an entity to this page's entity list, holding `markers`, with a tick for each of
    /// its components.
    ///
    /// The row's values were pushed first, and checked by
    /// [`misaligned_component`](Self::misaligned_component).
    pub(crate) fn add_entity(
        &mut self,
        entity_id: EntityId,
        markers: &[ComponentKey],
        observed: &KeySet,
        written_at: impl Fn(ComponentKey) -> Tick,
    ) {
        let row = self.entities.len();
        self.entities.push(entity_id);
        for key in &self.keys {
            self.ticks
                .entry(*key)
                .or_default()
                .push(written_at(*key), row, observed.contains(key));
        }
        for (key, marker) in &mut self.markers {
            let held = markers.contains(key);
            if held {
                marker.keep(row);
            }
            // The row's place among the ticks, though it holds nothing there.
            let tick = if held {
                written_at(*key)
            } else {
                Tick::default()
            };
            let ticks = self.ticks.entry(*key).or_default();
            ticks.push(tick, row, observed.contains(key));
        }
    }

    /// Moves every row of `from`, of the same signature, to the end of this page, as written at
    /// `now`. Returns the row the first has.
    ///
    /// Nothing is copied: both pages' columns are their own already
    /// ([`make_own`](Self::make_own)), and this one knows every marker of `from`.
    pub(crate) fn append(&mut self, mut from: Self, observed: &KeySet, now: Tick) -> u32 {
        let base = self.entities.len();
        self.entities.append(&mut from.entities);
        for (key, column) in &mut self.columns {
            if let Some(more) = from.columns.get_mut(key) {
                column.append_from(&mut **more);
            }
        }
        for (key, more) in from.markers {
            if let Some(marker) = self.markers.get_mut(&key) {
                marker.append(more, base);
            }
        }
        for row in base..self.entities.len() {
            for key in &self.keys {
                let ticks = self.ticks.entry(*key).or_default();
                ticks.push(now, row, observed.contains(key));
            }
            for (key, marker) in &self.markers {
                let tick = if marker.holds(row) {
                    now
                } else {
                    Tick::default()
                };
                let ticks = self.ticks.entry(*key).or_default();
                ticks.push(tick, row, observed.contains(key));
            }
        }
        base as u32
    }

    /// Lets rows of the page hold the marker `key`; `false` when they could already, or
    /// `registry` does not know it.
    pub(crate) fn make_marker(&mut self, key: ComponentKey, registry: &ComponentRegistry) -> bool {
        if self.markers.contains_key(&key) {
            return false;
        }
        let Some(vtable) = registry.vtable(key) else {
            return false;
        };
        let marker = MarkerColumn::new(vtable.columns.create_column());
        self.markers.insert(key, marker);
        self.ticks.entry(key).or_default();
        true
    }

    /// Returns the page as it is now, sharing its columns with this one until either writes.
    pub(crate) fn photo(&mut self) -> Self {
        let columns = self.columns.iter_mut();
        let markers = self.markers.iter_mut();
        Self {
            domain: self.domain,
            group: self.group,
            zones: self.zones.clone(),
            columns: columns.map(|(key, c)| (*key, c.share())).collect(),
            entities: self.entities.clone(),
            keys: self.keys.clone(),
            markers: markers.map(|(key, m)| (*key, m.photo())).collect(),
            ticks: self.ticks.clone(),
            order: self.order,
            has_orphans: self.has_orphans,
        }
    }

    /// Creates a page of `domain` for `keys`, sorted, with no row yet in `columns`.
    pub(crate) fn new(
        domain: SemanticDomain,
        group: PageGroup,
        keys: Vec<ComponentKey>,
        columns: ColumnMap,
    ) -> Self {
        Self {
            domain,
            group,
            zones: ZoneRows::default(),
            columns,
            entities: Vec::new(),
            keys,
            markers: Default::default(),
            ticks: Default::default(),
            order: 0,
            has_orphans: false,
        }
    }

    /// Returns a page for the same rows as this one, with none.
    pub(crate) fn blank(&self, registry: &ComponentRegistry) -> Self {
        let columns = registry.create_columns_for_signature(&self.keys);
        let mut page = Self::new(self.domain, self.group, self.keys.clone(), columns);
        for key in self.markers.keys() {
            page.make_marker(*key, registry);
        }
        page
    }

    /// Returns this page's slot with nothing in it, its order version moved on.
    pub(crate) fn emptied(&self) -> Self {
        let group = PageGroup::Game;
        Self {
            order: self.order + 1,
            ..Self::new(self.domain, group, Vec::new(), ColumnMap::default())
        }
    }

    /// Takes over from `now`, the same slot of the world this page is put back into.
    ///
    /// A component neither wrote since the photo keeps the ticks `now` has of it.
    /// Returns the others, `None` when nothing of the page changed.
    pub(crate) fn take_over(&mut self, now: &mut Self) -> Option<Vec<ComponentKey>> {
        if self.order != now.order || self.entities != now.entities {
            // (page id, ω) never names two states of a slot.
            self.order = self.order.max(now.order) + 1;
            return Some(
                self.keys
                    .iter()
                    .chain(self.markers.keys())
                    .copied()
                    .collect(),
            );
        }
        let mut written = Vec::new();
        let columns = self.columns.iter().map(|(key, column)| {
            let same = now.columns.get(key).is_some_and(|c| c.is_one_with(column));
            (*key, same)
        });
        let markers = self.markers.iter().map(|(key, marker)| {
            let same = now.markers.get(key);
            let same = same.is_some_and(|m| m.values.is_one_with(&marker.values));
            (*key, same)
        });
        for (key, same) in columns.chain(markers) {
            match now.ticks.remove(&key).filter(|_| same) {
                Some(ticks) => _ = self.ticks.insert(key, ticks),
                None => written.push(key),
            }
        }
        // A marker the page never had, given to a row since.
        let mut since = now.markers.iter();
        let given = since.any(|(key, m)| m.count() > 0 && !self.markers.contains_key(key));
        (given || !written.is_empty()).then_some(written)
    }

    /// Makes every column the page's own, before a row is moved in each.
    ///
    /// A component whose `Clone` panics does it here, with no row moved.
    pub(crate) fn make_own(&mut self) {
        self.columns.values_mut().for_each(PageColumn::make_own);
        let markers = self.markers.values_mut();
        markers.for_each(|marker| marker.values.make_own());
    }

    /// Removes row `row_index` from every column, moving the last row into its place.
    ///
    /// The columns are the page's own already ([`make_own`](Self::make_own)).
    /// The caller updates the metadata of the entity moved from the last row,
    /// and does so first: a component whose drop panics unwinds from here, once
    /// the row has left every column.
    pub(crate) fn swap_remove_row(&mut self, row_index: u32) {
        let row = row_index as usize;
        let last = self.entities.len() - 1;
        self.entities.swap_remove(row);
        for marker in self.markers.values_mut() {
            marker.follow_swap_remove(row, last);
        }
        // The ticks follow their rows; the order moved, no value did.
        for ticks in self.ticks.values_mut() {
            ticks.swap_remove(row);
        }
        self.order += 1;
        RowRemoval {
            columns: self.columns.values_mut(),
            markers: self.markers.values_mut(),
            row,
        }
        .run();
    }

    /// Returns a component whose hook did not write exactly one value for a new row holding
    /// `markers`.
    ///
    /// `None` once the row was pushed whole, so its entity can be added.
    pub(crate) fn misaligned_component(&self, markers: &[ComponentKey]) -> Option<ComponentKey> {
        let rows = self.entities.len() + 1;
        let column = self.columns.iter().find(|(_, column)| column.len() != rows);
        let marker = || {
            self.markers.iter().find(|(key, marker)| {
                let given = usize::from(markers.contains(key));
                marker.values.len() != marker.count() + given
            })
        };
        column
            .map(|(key, _)| *key)
            .or_else(|| marker().map(|(key, _)| *key))
    }

    /// Drops the values pushed for a row whose entity was not added.
    pub(crate) fn drop_unfinished_row(&mut self) {
        let rows = self.entities.len();
        for column in self.columns.values_mut() {
            column.cut(rows);
        }
        for marker in self.markers.values_mut() {
            marker.drop_spare_values();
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

    /// Returns whether row `row` holds component `key`.
    ///
    /// Every row holds each component of the signature; of a marker, each row says.
    #[inline]
    pub fn holds(&self, key: ComponentKey, row: usize) -> bool {
        (row < self.entities.len() && self.columns.contains_key(&key))
            || self.holds_marker(key, row)
    }

    /// Returns whether row `row` holds the marker `key`.
    #[inline]
    pub(crate) fn holds_marker(&self, key: ComponentKey, row: usize) -> bool {
        self.markers
            .get(&key)
            .is_some_and(|marker| marker.holds(row))
    }

    /// Returns how many rows hold component `key`, dead rows included.
    pub(crate) fn holders(&self, key: ComponentKey) -> usize {
        if self.columns.contains_key(&key) {
            self.entities.len()
        } else {
            self.markers.get(&key).map_or(0, MarkerColumn::count)
        }
    }

    /// Returns the markers row `row` holds.
    pub(crate) fn markers_of(&self, row: usize) -> impl Iterator<Item = ComponentKey> + '_ {
        self.markers
            .iter()
            .filter(move |(_, marker)| marker.holds(row))
            .map(|(key, _)| *key)
    }

    /// Returns where row `row`'s value of component `key` is: a column, and the row in it.
    ///
    /// `None` when the row does not hold it.
    #[inline]
    pub(crate) fn cell(&self, key: ComponentKey, row: usize) -> Option<(&dyn AnyVec, usize)> {
        if let Some(column) = self.columns.get(&key) {
            return Some((&**column, row));
        }
        let marker = self.markers.get(&key)?;
        marker.holds(row).then(|| (&*marker.values, 0))
    }

    /// Returns the column, or the marker's values, a new row's `key` is pushed into.
    pub(crate) fn values_mut(&mut self, key: ComponentKey) -> Option<&mut dyn AnyVec> {
        if let Some(column) = self.columns.get_mut(&key) {
            return Some(&mut **column);
        }
        Some(&mut *self.markers.get_mut(&key)?.values)
    }

    /// Returns where row `row`'s value of component `key` is, as [`cell`](Self::cell) does,
    /// writable.
    #[inline]
    pub(crate) fn cell_mut(
        &mut self,
        key: ComponentKey,
        row: usize,
    ) -> Option<(&mut dyn AnyVec, usize)> {
        let (values, at, _) = self.cell_and_ticks_mut(key, row)?;
        Some((values, at))
    }

    /// Returns [`cell_mut`](Self::cell_mut), and the component's ticks beside it.
    pub(crate) fn cell_and_ticks_mut(
        &mut self,
        key: ComponentKey,
        row: usize,
    ) -> Option<(&mut dyn AnyVec, usize, &mut TickMap)> {
        if let Some(column) = self.columns.get_mut(&key) {
            return Some((&mut **column, row, &mut self.ticks));
        }
        let marker = self.markers.get_mut(&key)?;
        marker
            .holds(row)
            .then(|| (&mut *marker.values, 0, &mut self.ticks))
    }

    /// Returns ω, the page's order version: it moves whenever a row changes place.
    pub fn order(&self) -> u64 {
        self.order
    }
}

/// A page's column ticks, by key, hashed like its columns.
pub(crate) type TickMap = KeyMap<ColumnTicks>;

/// The removal of one row's values from the columns and markers not reached yet, finished
/// even when unwinding.
struct RowRemoval<'a> {
    columns: ValuesMut<'a, ComponentKey, PageColumn>,
    markers: ValuesMut<'a, ComponentKey, MarkerColumn>,
    row: usize,
}

impl RowRemoval<'_> {
    fn run(&mut self) {
        for column in self.columns.by_ref() {
            column.swap_remove_any(self.row);
        }
        for marker in self.markers.by_ref() {
            marker.drop_spare_values();
        }
    }
}

impl Drop for RowRemoval<'_> {
    fn drop(&mut self) {
        self.run();
    }
}
