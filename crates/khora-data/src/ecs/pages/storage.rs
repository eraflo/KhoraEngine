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

use crate::ecs::component_types::component_key::{KeyMap, SignatureMap};
use crate::ecs::component_types::component_registry::ComponentRegistry;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::pages::signature_pages::SignaturePages;
use crate::ecs::{ComponentKey, DomainBitset, SemanticDomain};
use khora_core::ecs::ZoneId;
use std::collections::{BTreeSet, VecDeque};

/// How many rows of a signature give a zone a page of its own.
///
/// Measured: a query pays about 20 ns per page it visits, a zone leaving about 300 ns per
/// row on a page it shares. At 128 a zone leaves few rows behind, and a page is worth its visit.
const ZONE_ROWS: usize = 128;

/// A world's component pages, with the signature map and the per-domain bitsets.
pub(crate) struct StorageManager {
    /// Every page slot, indexed by page id.
    pub(crate) pages: Vec<ComponentPage>,
    /// The pages of each signature (sorted component keys), per domain by [`SemanticDomain::index`].
    ///
    /// By domain too: the page of a component since moved to another domain
    /// keeps its signature until its dead rows are compacted.
    archetype_map: [SignatureMap<SignaturePages>; SemanticDomain::COUNT],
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
    /// How many rows of one signature give a zone a page of its own.
    pub(crate) zone_rows: usize,
    /// The groups whose rows may be on the wrong page for their size: a page, and the zone.
    pub(crate) regroup: BTreeSet<(u32, ZoneId)>,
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
            zone_rows: ZONE_ROWS,
            regroup: BTreeSet::new(),
        }
    }

    /// Returns the storage as it is now, its columns shared with this one until either writes.
    pub(crate) fn photo(&mut self) -> Self {
        let pages = self.pages.iter_mut().map(ComponentPage::photo).collect();
        self.with_pages(pages)
    }

    /// Returns another storage of the same rows; only the columns this one alone holds are copied.
    pub(crate) fn another(&self) -> Self {
        self.with_pages(self.pages.clone())
    }

    /// Returns a storage as this one, on `pages`.
    fn with_pages(&self, pages: Vec<ComponentPage>) -> Self {
        Self {
            pages,
            archetype_map: self.archetype_map.clone(),
            pages_naming: self.pages_naming.clone(),
            registry: self.registry.photo(),
            domain_bitsets: self.domain_bitsets.clone(),
            dirty_pages: self.dirty_pages.clone(),
            free_pages: self.free_pages.clone(),
            zone_rows: self.zone_rows,
            regroup: self.regroup.clone(),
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

    /// Gives `page` a slot, a freed one first, as the page of its signature and group; returns
    /// its id.
    pub(crate) fn put_page(&mut self, page: ComponentPage) -> u32 {
        let (domain, group, keys) = (page.domain, page.group, page.keys.clone());
        let named: Vec<ComponentKey> = keys.iter().chain(page.markers.keys()).copied().collect();
        let page_id = if let Some(reused) = self.free_pages.pop() {
            // The slot's order version carries on: (page id, ω) never names two
            // states of the slot.
            let mut page = page;
            page.order = page.order.max(self.pages[reused as usize].order) + 1;
            self.pages[reused as usize] = page;
            reused
        } else {
            let id = self.pages.len() as u32;
            self.pages.push(page);
            id
        };

        for key in named {
            self.name_page(key, page_id);
        }
        let pages = self.archetype_map[domain.index()].entry(keys).or_default();
        pages.set(group, Some(page_id));
        page_id
    }

    /// Takes page `page_id` out with all its rows, leaving its slot free.
    pub(crate) fn take_page(&mut self, page_id: u32) -> ComponentPage {
        self.forget_page(page_id);
        let slot = &mut self.pages[page_id as usize];
        let empty = slot.emptied();
        self.free_pages.push(page_id);
        std::mem::replace(slot, empty)
    }

    /// Forgets page `page_id` as the page of its signature and group, and as naming its
    /// components.
    fn forget_page(&mut self, page_id: u32) {
        let page = &self.pages[page_id as usize];
        for key in page.keys.iter().chain(page.markers.keys()) {
            if let Some(naming) = self.pages_naming.get_mut(key) {
                naming.retain(|id| *id != page_id);
            }
        }
        let signatures = &mut self.archetype_map[page.domain.index()];
        if let Some(pages) = signatures.get_mut(&page.keys) {
            pages.set(page.group, None);
            if pages.is_empty() {
                signatures.remove(&page.keys);
            }
        }
    }

    /// Lets rows of page `page_id` hold the marker `key`, if they could not yet.
    pub(crate) fn make_marker(&mut self, page_id: u32, key: ComponentKey) {
        if self.pages[page_id as usize].make_marker(key, &self.registry) {
            self.name_page(key, page_id);
        }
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
        self.forget_page(page_id);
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

    /// Returns the page of `domain` a row of `zone` with `signature` goes on, creating it if needed.
    ///
    /// A zone with no page of its own writes on the shared one.
    /// `signature` holds sorted keys, all of `domain`, and no marker: it is empty
    /// for an entity that holds only markers there.
    pub(crate) fn find_or_create_page(
        &mut self,
        domain: SemanticDomain,
        signature: &[ComponentKey],
        zone: Option<ZoneId>,
    ) -> u32 {
        let pages = self.archetype_map[domain.index()].get(signature);
        let shared = zone.map_or(PageGroup::Game, |_| PageGroup::Shared);
        let group = pages.map_or(shared, |pages| pages.group_for(zone));
        // Every spawn and migration asks: the signature is looked up once.
        if let Some(page_id) = pages.and_then(|pages| pages.of(group)) {
            return page_id;
        }
        self.find_or_create_page_of(domain, signature, group)
    }

    /// Returns the page of `domain`, `signature` and `group`, if there is one.
    pub(crate) fn find_page_of(
        &self,
        domain: SemanticDomain,
        signature: &[ComponentKey],
        group: PageGroup,
    ) -> Option<u32> {
        let pages = self.archetype_map[domain.index()].get(signature)?;
        pages.of(group)
    }

    /// Returns the page of `domain`, `signature` and `group`, creating it if needed.
    pub(crate) fn find_or_create_page_of(
        &mut self,
        domain: SemanticDomain,
        signature: &[ComponentKey],
        group: PageGroup,
    ) -> u32 {
        if let Some(page_id) = self.find_page_of(domain, signature, group) {
            return page_id;
        }
        let columns = self.registry.create_columns_for_signature(signature);
        self.put_page(ComponentPage::new(
            domain,
            group,
            signature.to_vec(),
            columns,
        ))
    }

    /// Counts a live row of `zone` more on page `page_id`.
    pub(crate) fn gain_row(&mut self, page_id: u32, zone: Option<ZoneId>) {
        let Some(zone) = zone else { return };
        let page = &mut self.pages[page_id as usize];
        let rows = page.zones.gain(zone);
        // The first row on a page of its own: written on as it emptied, it may be too few.
        let asks = match page.group {
            PageGroup::Shared => self.zone_rows,
            _ => 1,
        };
        if rows == asks {
            self.regroup.insert((page_id, zone));
        }
    }

    /// Counts a live row of `zone` less on page `page_id`.
    pub(crate) fn lose_row(&mut self, page_id: u32, zone: Option<ZoneId>) {
        let Some(zone) = zone else { return };
        let page = &mut self.pages[page_id as usize];
        let rows = page.zones.lose(zone);
        if page.group != PageGroup::Shared && rows < self.fewest_rows_of_its_own().max(1) {
            self.regroup.insert((page_id, zone));
        }
    }

    /// Returns the fewest rows with which a zone keeps a page of its own.
    ///
    /// Well under what gives it one, so a group near either does not go back and forth.
    pub(crate) fn fewest_rows_of_its_own(&self) -> usize {
        self.zone_rows / 4
    }
}

#[cfg(test)]
mod tests {
    //! The index of pages by component agrees with the pages.

    use super::*;
    use crate::ecs::{ColumnMap, Transform};

    /// The domain of every page here: the index reads the components alone.
    const DOMAIN: SemanticDomain = SemanticDomain::Spatial;

    /// A page of `keys` with no column.
    fn page(keys: Vec<ComponentKey>) -> ComponentPage {
        ComponentPage::new(DOMAIN, PageGroup::Game, keys, ColumnMap::default())
    }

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
            .map(|keys| storage.put_page(page(sorted(keys.clone()))))
            .collect();
        check(&storage, "allocated");

        storage.mark_page_free(ids[2]);
        storage.mark_page_free(ids[0]);
        check(&storage, "two freed");

        // The freed slots come back under other signatures, below pages in use.
        storage.put_page(page(sorted(vec![a, c])));
        storage.put_page(page(vec![c]));
        check(&storage, "slots reused");
    }

    #[test]
    fn an_unknown_component_and_an_empty_signature_match_no_page() {
        let mut storage = StorageManager::new(ComponentRegistry::default());
        storage.put_page(page(vec![ComponentKey::named("A")]));
        let unknown = [ComponentKey::named("Never")];
        assert_eq!(storage.pages_naming_all(&unknown).count(), 0);
        assert_eq!(storage.pages_naming_all(&[]).count(), 0);
    }
}
