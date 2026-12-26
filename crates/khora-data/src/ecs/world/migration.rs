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

//! Adding a component to an entity or removing one, by component key.
//!
//! A component with a column moves the entity's row to another page; a marker
//! is put on the row, or taken off it, where it is. Whether the component has a
//! Rust type or is known only at run time changes nothing.

use khora_core::ecs::entity::EntityId;

use super::component_access::{AddComponentError, RemoveComponentError};
use super::World;
use crate::ecs::page::PageIndex;
use crate::ecs::{AnyVec, ComponentKey, ComponentPage, SemanticDomain, Tick};

impl World {
    /// Adds component `key` to `entity`, `push` writing its value as the new row of its column.
    ///
    /// The entity's row migrates to the page of its new signature; the old row
    /// is returned and left for compaction. A marker moves no row, so returns none.
    pub(crate) fn attach(
        &mut self,
        entity_id: EntityId,
        key: ComponentKey,
        push: impl FnOnce(&mut dyn AnyVec),
    ) -> Result<Option<PageIndex>, AddComponentError> {
        let now = self.clock.tick;
        self.attach_at(entity_id, key, push, now)
    }

    /// Adds component `key` as [`attach`](Self::attach) does, its row noted as
    /// written at `added_at`.
    ///
    /// A component moved rather than added keeps its tick.
    pub(crate) fn attach_at(
        &mut self,
        entity_id: EntityId,
        key: ComponentKey,
        push: impl FnOnce(&mut dyn AnyVec),
        added_at: Tick,
    ) -> Result<Option<PageIndex>, AddComponentError> {
        if !self.contains(entity_id) {
            return Err(AddComponentError::EntityNotFound);
        }
        let Some(marker) = self.storage.registry.vtable(key).map(|v| v.marker) else {
            return Err(AddComponentError::ComponentNotRegistered);
        };
        let Some((vtable, old)) = self.row_location(entity_id, key) else {
            let Some(domain) = self.storage.registry.domain_of(key) else {
                return Err(AddComponentError::ComponentNotRegistered);
            };
            let signature = if marker { &[][..] } else { &[key][..] };
            self.write_row(
                entity_id,
                (domain, None),
                signature,
                Some((key, added_at)),
                push,
            );
            return Ok(None);
        };

        let domain = vtable.domain;
        let page = &self.storage.pages[old.page_id as usize];
        if page.holds(key, old.row_index as usize) {
            return Err(AddComponentError::ComponentAlreadyExists);
        }
        if marker {
            self.put_marker_on(old, key, push, added_at);
            return Ok(None);
        }
        let mut signature = page.keys.clone();
        let at = signature.binary_search(&key).unwrap_or_else(|at| at);
        signature.insert(at, key);
        self.write_row(
            entity_id,
            (domain, Some(old)),
            &signature,
            Some((key, added_at)),
            push,
        );
        self.orphan_row(old.page_id);
        Ok(Some(old))
    }

    /// Removes component `key` from `entity`, keeping every other component:
    /// the reverse of [`attach`](Self::attach).
    ///
    /// Returns the row it left behind, if it left one.
    pub(crate) fn detach(
        &mut self,
        entity_id: EntityId,
        key: ComponentKey,
    ) -> Result<Option<PageIndex>, RemoveComponentError> {
        if !self.contains(entity_id) {
            return Err(RemoveComponentError::EntityNotFound);
        }
        let Some(vtable) = self.storage.registry.vtable(key) else {
            return Err(RemoveComponentError::ComponentNotRegistered);
        };
        let (domain, marker) = (vtable.domain, vtable.marker);
        let Some((_, loc)) = self.row_location(entity_id, key) else {
            return Err(RemoveComponentError::ComponentNotPresent);
        };
        let row = loc.row_index as usize;
        let page = &self.storage.pages[loc.page_id as usize];
        if !page.holds(key, row) {
            return Err(RemoveComponentError::ComponentNotPresent);
        }

        let mut staying = page.keys.clone();
        staying.retain(|kept| *kept != key);
        let empties = staying.is_empty() && page.markers_of(row).all(|kept| kept == key);
        let left = if empties || !marker {
            self.leave_row(entity_id, domain, loc, (!empties).then_some(&*staying));
            Some(loc)
        } else {
            self.note_page_changed(loc.page_id);
            None
        };
        // Last: dropping the marker's value may panic.
        if marker {
            let page = &mut self.storage.pages[loc.page_id as usize];
            if let Some(marker) = page.markers.get_mut(&key) {
                marker.take(row);
            }
        }
        Ok(left)
    }

    /// Leaves the live `entity_id`'s row of `domain`, at `loc`, for compaction.
    ///
    /// Its components of the signature `staying` move to that signature's
    /// page, with every marker of the row. With `None`, nothing stays: the
    /// entity leaves the domain.
    pub(super) fn leave_row(
        &mut self,
        entity_id: EntityId,
        domain: SemanticDomain,
        loc: PageIndex,
        staying: Option<&[ComponentKey]>,
    ) {
        match staying {
            Some(signature) => {
                self.write_row(entity_id, (domain, Some(loc)), signature, None, |_| {});
            }
            None => {
                if let Some(metadata) = self.entities.get_metadata_mut(entity_id) {
                    metadata.locations.remove(domain);
                }
                self.storage.domain_bitsets[domain.index()].clear(entity_id.index);
            }
        }
        self.orphan_row(loc.page_id);
    }

    /// Puts the marker `key` on the row at `loc`, noted as written at `added_at`.
    fn put_marker_on(
        &mut self,
        loc: PageIndex,
        key: ComponentKey,
        push: impl FnOnce(&mut dyn AnyVec),
        added_at: Tick,
    ) {
        let row = loc.row_index as usize;
        self.storage.make_marker(loc.page_id, key);
        let marker = self.storage.pages[loc.page_id as usize]
            .markers
            .get_mut(&key);
        if !marker.is_some_and(|marker| marker.give(row, push)) {
            self.storage.registry.refuse_row(key);
        }
        self.stamp_row_at(loc.page_id, key, row, added_at);
    }

    /// Writes `entity_id`'s new row in a domain, on the page of `signature`, and points it there.
    ///
    /// `place` is the domain and the entity's row there, if it has one: its
    /// values of `signature` and its markers are copied, with the ticks they
    /// had, since a move is not a change. `added` is the component `push`
    /// writes the value of, and its tick.
    fn write_row(
        &mut self,
        entity_id: EntityId,
        (domain, from): (SemanticDomain, Option<PageIndex>),
        signature: &[ComponentKey],
        added: Option<(ComponentKey, Tick)>,
        push: impl FnOnce(&mut dyn AnyVec),
    ) {
        let mut markers: Vec<ComponentKey> = from.map_or(Vec::new(), |loc| {
            let page = &self.storage.pages[loc.page_id as usize];
            page.markers_of(loc.row_index as usize).collect()
        });
        let kept: Vec<ComponentKey> = signature
            .iter()
            .chain(&markers)
            .copied()
            .filter(|key| added.is_none_or(|(added, _)| added != *key))
            .collect();
        markers.extend(
            added
                .map(|(key, _)| key)
                .filter(|key| !signature.contains(key)),
        );

        let dest_page_id = self.storage.find_or_create_page(domain, signature);
        for &marker in &markers {
            self.storage.make_marker(dest_page_id, marker);
        }
        let storage = &mut self.storage;
        let (source, dest) = match from {
            // A differing signature is a different page.
            Some(loc) => {
                let (source, dest) = two_pages(
                    &mut storage.pages,
                    loc.page_id as usize,
                    dest_page_id as usize,
                );
                (Some((source, loc.row_index as usize)), dest)
            }
            None => (None, &mut storage.pages[dest_page_id as usize]),
        };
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
                storage.registry.copy_row(key, column, at, values);
                let tick = source.ticks.get(&key).map(|ticks| ticks.carried(row));
                carried.push((key, tick.unwrap_or_default()));
            }
        }
        let added_at = added.map_or(Tick::default(), |(_, tick)| tick);
        if let Some(values) = added.and_then(|(key, _)| dest.0.values_mut(key)) {
            push(values);
        }
        storage.registry.check_new_row(dest.0, &markers);
        // Sorted: a lookup per component keeps a migration linear in the
        // entity's width, not quadratic.
        carried.sort_unstable_by_key(|(key, _)| *key);
        dest.0
            .add_entity(entity_id, &markers, &self.clock.observed, |key| {
                carried
                    .binary_search_by_key(&key, |(kept, _)| *kept)
                    .map_or(added_at, |at| carried[at].1)
            });
        drop(dest);

        self.note_page_changed(dest_page_id);
        if let Some(metadata) = self.entities.get_metadata_mut(entity_id) {
            let location = PageIndex {
                page_id: dest_page_id,
                row_index,
            };
            metadata.locations.insert(domain, location);
        }
        self.storage.domain_bitsets[domain.index()].set(entity_id.index);
    }
}

/// A page being given a row; takes back the values pushed if the entity is never added.
struct NewRow<'a>(&'a mut ComponentPage);

impl Drop for NewRow<'_> {
    fn drop(&mut self) {
        self.0.drop_unfinished_row();
    }
}

/// Returns pages `src` (shared) and `dest` (writable) of `pages`.
///
/// # Panics
///
/// If `src == dest`: a migration moves a row between two signatures, so two pages.
fn two_pages<T>(pages: &mut [T], src: usize, dest: usize) -> (&T, &mut T) {
    assert_ne!(src, dest, "a migration moves a row between two pages");
    if src < dest {
        let (low, high) = pages.split_at_mut(dest);
        (&low[src], &mut high[0])
    } else {
        let (low, high) = pages.split_at_mut(src);
        (&high[0], &mut low[dest])
    }
}
