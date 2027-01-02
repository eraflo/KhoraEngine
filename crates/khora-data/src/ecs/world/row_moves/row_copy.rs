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

//! Writing an entity's row on a page, from the row it has on another.

use khora_core::ecs::entity::EntityId;

use crate::ecs::component_types::component_key::KeySet;
use crate::ecs::{AnyVec, ComponentKey, ComponentPage, ComponentRegistry, Tick};

/// Where a row is copied from: a page, and the row there.
pub(super) type Source<'p> = Option<(&'p ComponentPage, usize)>;

/// What writes rows on pages: the components, and those whose rows keep a tick.
#[derive(Clone, Copy)]
pub(in crate::ecs::world) struct RowWriter<'w> {
    pub(in crate::ecs::world) registry: &'w ComponentRegistry,
    pub(in crate::ecs::world) observed: &'w KeySet,
}

impl RowWriter<'_> {
    /// Adds a row for `entity` at the end of `dest`, and returns which.
    ///
    /// The values of `dest`'s signature and the markers `source` has are copied, with the
    /// ticks they had: a move is not a change. `added` is the component `push` writes the
    /// value of, and its tick. `dest` knows each marker the row takes already.
    pub(in crate::ecs::world) fn write(
        self,
        dest: &mut ComponentPage,
        entity: EntityId,
        source: Source<'_>,
        added: Option<(ComponentKey, Tick)>,
        push: impl FnOnce(&mut dyn AnyVec),
    ) -> u32 {
        let mut markers: Vec<ComponentKey> =
            source.map_or(Vec::new(), |(page, row)| page.markers_of(row).collect());
        let kept: Vec<ComponentKey> = (dest.keys.iter().chain(&markers))
            .copied()
            .filter(|key| added.is_none_or(|(added, _)| added != *key))
            .collect();
        markers.extend(
            added
                .map(|(key, _)| key)
                .filter(|key| dest.keys.binary_search(key).is_err()),
        );

        let dest = NewRow(dest);
        let row_index = dest.0.entities.len() as u32;
        let mut carried: Vec<(ComponentKey, Tick)> = Vec::with_capacity(kept.len());
        if let Some((source, row)) = source {
            for key in kept {
                let (Some((column, at)), Some(values)) =
                    (source.cell(key, row), dest.0.values_mut(key))
                else {
                    continue;
                };
                self.registry.copy_row(key, column, at, values);
                let tick = source.ticks.get(&key).map(|ticks| ticks.carried(row));
                carried.push((key, tick.unwrap_or_default()));
            }
        }
        let added_at = added.map_or(Tick::default(), |(_, tick)| tick);
        if let Some(values) = added.and_then(|(key, _)| dest.0.values_mut(key)) {
            push(values);
        }
        self.registry.check_new_row(dest.0, &markers);
        // Sorted: a lookup per component keeps a migration linear in the
        // entity's width, not quadratic.
        carried.sort_unstable_by_key(|(key, _)| *key);
        dest.0.add_entity(entity, &markers, self.observed, |key| {
            carried
                .binary_search_by_key(&key, |(kept, _)| *kept)
                .map_or(added_at, |at| carried[at].1)
        });
        row_index
    }
}

/// A page being given a row; takes back the values pushed if the entity is never added.
struct NewRow<'a>(&'a mut ComponentPage);

impl Drop for NewRow<'_> {
    fn drop(&mut self) {
        self.0.drop_unfinished_row();
    }
}
