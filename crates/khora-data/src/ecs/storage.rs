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

//! A world's pages, the signature each is found by, and its domain bitsets.

use crate::ecs::component_key::{KeyMap, SignatureMap};
use crate::ecs::component_registry::ComponentRegistry;
use crate::ecs::marker_column::MarkerColumn;
use crate::ecs::page::ComponentPage;
use crate::ecs::{ColumnMap, ComponentKey, DomainBitset, SemanticDomain};
use std::collections::VecDeque;

/// A world's component pages, with the signature map and the per-domain bitsets.
pub(crate) struct StorageManager {
    /// Every page slot, indexed by page id.
    pub(crate) pages: Vec<ComponentPage>,
    /// The page of each signature (sorted component keys), per domain by [`SemanticDomain::index`].
    ///
    /// By domain too: the page of a component since moved to another domain
    /// keeps its signature until its dead rows are compacted.
    archetype_map: [SignatureMap<u32>; SemanticDomain::COUNT],
    /// The pages with a column of each component, or a mark of it, in page order.
    ///
    /// A query reads the pages of its rarest component, never every page.
    pages_naming: KeyMap<Vec<u32>>,
    /// The world's components.
    pub(crate) registry: ComponentRegistry,
    /// Per domain, by [`SemanticDomain::index`], bit `i` set when entity `i` has components in it.
    pub(crate) domain_bitsets: [DomainBitset; SemanticDomain::COUNT],
    /// The pages that hold an orphaned row, in the order they gained their first.
    ///
    /// A migration leaves its old row in place;
    /// [`EcsMaintenance`](crate::ecs::EcsMaintenance) compacts these pages.
    pub(crate) dirty_pages: VecDeque<u32>,
    /// Slots in [`pages`](Self::pages) emptied by compaction, for the next allocation.
    ///
    /// Kept in place: removing one would shift every higher page id, which
    /// entity metadata stores. No metadata names an empty page.
    pub(crate) free_pages: Vec<u32>,
}

impl StorageManager {
    /// Creates a new `StorageManager` with the provided component registry.
    pub fn new(registry: ComponentRegistry) -> Self {
        Self {
            pages: Vec::new(),
            archetype_map: Default::default(),
            pages_naming: KeyMap::default(),
            registry,
            domain_bitsets: Default::default(),
            dirty_pages: VecDeque::new(),
            free_pages: Vec::new(),
        }
    }

    /// Returns the storage as it is now, its columns shared with this one until either writes.
    pub(crate) fn photo(&mut self) -> Self {
        Self {
            pages: self.pages.iter_mut().map(ComponentPage::photo).collect(),
            archetype_map: self.archetype_map.clone(),
            pages_naming: self.pages_naming.clone(),
            registry: self.registry.photo(),
            domain_bitsets: self.domain_bitsets.clone(),
            dirty_pages: self.dirty_pages.clone(),
            free_pages: self.free_pages.clone(),
        }
    }

    /// Puts back what `photo`, taken of this storage, holds; its components stay the photo's.
    ///
    /// Returns the storage as it was, and each page that changed with the components written.
    pub(crate) fn put_back(&mut self, photo: &mut Self) -> (Self, Vec<(u32, Vec<ComponentKey>)>) {
        let mut now = std::mem::replace(self, photo.photo());
        let mut changed = Vec::new();
        for (page_id, was) in now.pages.iter_mut().enumerate() {
            let written = match self.pages.get_mut(page_id) {
                Some(page) => {
                    let written = page.take_over(was);
                    // The photo holds the same rows: the next return finds them in place.
                    photo.pages[page_id].order = page.order;
                    written
                }
                // Made since: its slot stays, for its order version to carry on.
                None => {
                    self.free_pages.push(page_id as u32);
                    self.pages.push(was.emptied());
                    (was.row_count() > 0).then(Vec::new)
                }
            };
            changed.extend(written.map(|written| (page_id as u32, written)));
        }
        (now, changed)
    }

    /// Allocates a page of `domain` for `keys` with `columns`, reusing a freed slot first; returns its id.
    fn alloc_page(
        &mut self,
        domain: SemanticDomain,
        keys: Vec<ComponentKey>,
        columns: ColumnMap,
    ) -> u32 {
        let page = ComponentPage {
            domain,
            keys: keys.clone(),
            columns,
            markers: Default::default(),
            entities: Vec::new(),
            ticks: Default::default(),
            order: 0,
            has_orphans: false,
        };

        let page_id = if let Some(reused) = self.free_pages.pop() {
            // The slot's order version carries on: (page id, ω) never names two
            // states of the slot.
            let mut page = page;
            page.order = self.pages[reused as usize].order + 1;
            self.pages[reused as usize] = page;
            reused
        } else {
            let id = self.pages.len() as u32;
            self.pages.push(page);
            id
        };

        for key in &keys {
            self.name_page(*key, page_id);
        }
        self.archetype_map[domain.index()].insert(keys, page_id);
        page_id
    }

    /// Lets rows of page `page_id` hold the marker `key`, if they could not yet.
    pub(crate) fn make_marker(&mut self, page_id: u32, key: ComponentKey) {
        let page = &mut self.pages[page_id as usize];
        if page.markers.contains_key(&key) {
            return;
        }
        let Some(vtable) = self.registry.vtable(key) else {
            return;
        };
        let marker = MarkerColumn::new(vtable.columns.create_column());
        page.markers.insert(key, marker);
        page.ticks.entry(key).or_default();
        self.name_page(key, page_id);
    }

    /// Lists page `page_id` among those naming component `key`.
    fn name_page(&mut self, key: ComponentKey, page_id: u32) {
        let naming = self.pages_naming.entry(key).or_default();
        if let Err(at) = naming.binary_search(&page_id) {
            naming.insert(at, page_id);
        }
    }

    /// Queues an empty page's slot for reuse, forgetting its signature.
    ///
    /// Does nothing to a page that still holds rows.
    pub(crate) fn mark_page_free(&mut self, page_id: u32) {
        let Some(page) = self.pages.get(page_id as usize) else {
            return;
        };
        if !page.entities.is_empty() {
            return;
        }

        for key in page.keys.iter().chain(page.markers.keys()) {
            if let Some(naming) = self.pages_naming.get_mut(key) {
                naming.retain(|id| *id != page_id);
            }
        }
        self.archetype_map[page.domain.index()].remove(&page.keys);
        self.free_pages.push(page_id);
    }

    /// Returns the pages where a row may hold every key of `signature`, in page order.
    ///
    /// Pages with a column of each component, and a row that holds each marker.
    pub(crate) fn pages_naming_all<'s>(
        &'s self,
        signature: &'s [ComponentKey],
    ) -> impl Iterator<Item = (u32, &'s ComponentPage)> {
        let naming = |key: &ComponentKey| self.pages_naming.get(key).map_or(&[][..], Vec::as_slice);
        let rarest = signature.iter().map(naming).min_by_key(|pages| pages.len());
        rarest
            .unwrap_or_default()
            .iter()
            .map(|&page_id| (page_id, &self.pages[page_id as usize]))
            .filter(move |(_, page)| {
                signature.iter().all(|key| {
                    page.keys.binary_search(key).is_ok()
                        || page.markers.get(key).is_some_and(|m| m.count() > 0)
                })
            })
    }

    /// Returns the id of the page of `domain` whose signature is `signature`, creating it if needed.
    ///
    /// `signature` holds sorted keys, all of `domain`, and no marker: it is empty
    /// for an entity that holds only markers there.
    pub(crate) fn find_or_create_page(
        &mut self,
        domain: SemanticDomain,
        signature: &[ComponentKey],
    ) -> u32 {
        if let Some(&page_id) = self.archetype_map[domain.index()].get(signature) {
            return page_id;
        }

        let columns = self.registry.create_columns_for_signature(signature);
        self.alloc_page(domain, signature.to_vec(), columns)
    }
}

#[cfg(test)]
mod tests {
    //! The index of pages by component agrees with the pages.

    use super::*;
    use crate::ecs::Transform;

    /// The domain of every page here: the index reads the components alone.
    const DOMAIN: SemanticDomain = SemanticDomain::Spatial;

    /// The pages naming every key of `signature`, found by reading every page in use.
    fn by_reading_every_page(storage: &StorageManager, signature: &[ComponentKey]) -> Vec<u32> {
        (0..storage.pages.len() as u32)
            .filter(|id| !storage.free_pages.contains(id))
            .filter(|id| {
                let keys = &storage.pages[*id as usize].keys;
                signature.iter().all(|key| keys.contains(key))
            })
            .collect()
    }

    #[test]
    fn the_pages_of_a_signature_follow_allocation_and_reuse() {
        let mut storage = StorageManager::new(ComponentRegistry::default());
        let (a, b, c) = (
            ComponentKey::of::<Transform>(),
            ComponentKey::named("B"),
            ComponentKey::named("C"),
        );
        let signatures = [vec![a], vec![b], vec![a, b], vec![b, c], vec![a, b, c]];
        let check = |storage: &StorageManager, step: &str| {
            for signature in &signatures {
                let found: Vec<u32> = storage
                    .pages_naming_all(signature)
                    .map(|(id, _)| id)
                    .collect();
                assert_eq!(
                    found,
                    by_reading_every_page(storage, signature),
                    "{step}: {signature:?}"
                );
            }
        };

        let sorted = |mut keys: Vec<ComponentKey>| {
            keys.sort();
            keys
        };
        let ids: Vec<u32> = signatures
            .iter()
            .map(|keys| storage.alloc_page(DOMAIN, sorted(keys.clone()), ColumnMap::default()))
            .collect();
        check(&storage, "allocated");

        storage.mark_page_free(ids[2]);
        storage.mark_page_free(ids[0]);
        check(&storage, "two freed");

        // The freed slots come back under other signatures, below pages in use.
        storage.alloc_page(DOMAIN, sorted(vec![a, c]), ColumnMap::default());
        storage.alloc_page(DOMAIN, vec![c], ColumnMap::default());
        check(&storage, "slots reused");
    }

    #[test]
    fn an_unknown_component_and_an_empty_signature_match_no_page() {
        let mut storage = StorageManager::new(ComponentRegistry::default());
        storage.alloc_page(DOMAIN, vec![ComponentKey::named("A")], ColumnMap::default());
        let unknown = [ComponentKey::named("Never")];
        assert_eq!(storage.pages_naming_all(&unknown).count(), 0);
        assert_eq!(storage.pages_naming_all(&[]).count(), 0);
    }
}
