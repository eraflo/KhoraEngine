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

//! [`NamedIndex`], the named set of a world kept page by page.

mod page_names;
mod shared;
mod sheets;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Weak};

use khora_core::asset::NamedAsset;
use khora_core::Runtime;

use super::{
    declared_names_assets, declared_page_references, AssetPins, AssetReferenceRegistration,
    AssetStore, AssetValueRegistration, NamedSet, ReferenceScan,
};
use crate::ecs::{ComponentKey, ComponentPage, SheetId, Tick, World};
use page_names::PageNames;

pub use shared::SharedNamedIndex;

/// The reader the index reads every kind's store arrivals as.
const NAMED_INDEX: &str = "named_index";

/// How the rows of a component name their assets.
#[derive(Debug, Clone, Copy)]
enum Holder {
    /// A registered holder, by its name, read a page at a time.
    Registered {
        /// The holder's registered name.
        holder: &'static str,
        /// Appends what the rows of one page name.
        scan_page: fn(&World, usize, &mut Vec<NamedAsset>),
    },
    /// A component declared while the engine runs, with a field naming assets.
    Declared,
}

/// A root of the named set: an asset and the holder naming it, `None` for a declared field.
type Root = (Option<&'static str>, NamedAsset);

/// The assets a world names, kept by page: a refresh reads again only the pages that moved.
///
/// After each [`refresh`](Self::refresh), [`named`](Self::named) equals
/// [`NamedSet::scan`] of the same world, runtime and store. As every observer
/// of the world, it reads a write made in a later tick than its last refresh.
#[derive(Debug, Default)]
pub struct NamedIndex {
    /// The world last refreshed on, known by its published catalogue generation.
    world: Weak<AtomicU64>,
    /// The catalogue generation the holders were sorted under.
    catalog: Option<u64>,
    /// Each component whose rows can name assets, by key.
    holders: HashMap<ComponentKey, Holder>,
    /// What each page holding a holder column named, by page id.
    pages: HashMap<usize, PageNames>,
    /// What the photo under each sheet laid on the world names.
    sheets: HashMap<SheetId, Vec<Root>>,
    /// What each resource holder named, by its registration's address: two
    /// registrations may share a name.
    resources: HashMap<usize, Vec<NamedAsset>>,
    /// What the store's pins named at the last refresh.
    pins: Vec<NamedAsset>,
    /// How many times each root is named.
    roots: HashMap<Root, u32>,
    /// The roots closed over the store's values.
    closed: Arc<NamedSet>,
    /// Whether the closure must be redone at the next refresh.
    stale: bool,
    /// How many pages the last refresh read again.
    recounted: usize,
}

impl NamedIndex {
    /// Brings the set up to what `world`, its declared fields and `runtime`'s resources name, closed over `store`.
    ///
    /// What the photos laid on `world` name is named too: going back to one finds it.
    /// Reads again only the pages whose rows or order moved since the last
    /// refresh, every resource, and what the store's arrivals change. A
    /// refresh on another world than the last starts afresh.
    pub fn refresh(&mut self, world: &World, runtime: &Runtime, store: &AssetStore) {
        self.recounted = 0;
        let identity = Arc::downgrade(&world.catalog_generation());
        if !self.world.ptr_eq(&identity) {
            *self = NamedIndex {
                world: identity,
                stale: true,
                ..NamedIndex::default()
            };
        }
        let generation = world.components().generation();
        if self.catalog != Some(generation) {
            self.holders = holders_of(world);
            for (_, page) in std::mem::take(&mut self.pages) {
                self.uncount(&page.names);
            }
            self.catalog = Some(generation);
        }
        self.read_sheets(world);
        self.read_pages(world);
        self.read_resources(runtime);
        self.read_pins(store);
        self.read_arrivals(store);
        if self.stale {
            self.close(store);
        }
    }

    /// Returns the named set as of the last refresh.
    pub fn named(&self) -> Arc<NamedSet> {
        Arc::clone(&self.closed)
    }

    /// Returns how many pages the last refresh read again.
    pub fn pages_recounted(&self) -> usize {
        self.recounted
    }

    /// Reads again each page whose holder rows moved since it was last read.
    fn read_pages(&mut self, world: &World) {
        let mut seen = HashSet::new();
        for (page_id, page) in world.storage.pages.iter().enumerate() {
            let columns = columns_of(page, &self.holders);
            if columns.is_empty() || page.row_count() == 0 {
                continue;
            }
            seen.insert(page_id);
            let summaries = summaries_of(page, &columns);
            let known = self.pages.get(&page_id);
            if known.is_some_and(|names| names.are_of(page, summaries.as_ref())) {
                continue;
            }
            let names = names_of(world, page_id, &columns);
            self.recounted += 1;
            self.count(&names);
            let read = PageNames {
                order: page.order(),
                rows: page.row_count(),
                // A column keeping no ticks is read again at every refresh.
                summaries: summaries.unwrap_or_default(),
                names,
            };
            if let Some(before) = self.pages.insert(page_id, read) {
                self.uncount(&before.names);
            }
        }
        let gone: Vec<usize> = self
            .pages
            .keys()
            .filter(|page_id| !seen.contains(page_id))
            .copied()
            .collect();
        for page_id in gone {
            if let Some(before) = self.pages.remove(&page_id) {
                self.uncount(&before.names);
            }
        }
    }

    /// Reads every resource holder again, counting what changed.
    fn read_resources(&mut self, runtime: &Runtime) {
        for registration in AssetReferenceRegistration::holders() {
            let ReferenceScan::Resource { scan, .. } = registration.scan else {
                continue;
            };
            let mut named = Vec::new();
            scan(runtime, &mut named);
            let address = std::ptr::from_ref(registration) as usize;
            if self.resources.get(&address) == Some(&named) {
                continue;
            }
            let roots: Vec<Root> = named
                .iter()
                .map(|asset| (Some(registration.holder), *asset))
                .collect();
            self.count(&roots);
            if let Some(before) = self.resources.insert(address, named) {
                let before: Vec<Root> = before
                    .into_iter()
                    .map(|asset| (Some(registration.holder), asset))
                    .collect();
                self.uncount(&before);
            }
        }
    }

    /// Reads the store's pins again, counting what changed.
    fn read_pins(&mut self, store: &AssetStore) {
        let pinned = store.ledger::<AssetPins>().pinned();
        if pinned == self.pins {
            return;
        }
        // What is pinned is part of the set, though no root came or went.
        self.stale = true;
        let roots: Vec<Root> = pinned.iter().map(|asset| (None, *asset)).collect();
        self.count(&roots);
        let before: Vec<Root> = std::mem::replace(&mut self.pins, pinned)
            .into_iter()
            .map(|asset| (None, asset))
            .collect();
        self.uncount(&before);
    }

    /// Reads the store's arrivals: a named value that landed, changed or went
    /// changes what the set names through it.
    fn read_arrivals(&mut self, store: &AssetStore) {
        let mut changed = Vec::new();
        for binding in inventory::iter::<AssetValueRegistration> {
            changed.clear();
            let resynced = (binding.changed_since)(store, NAMED_INDEX, &mut changed);
            if resynced
                || changed
                    .iter()
                    .any(|uuid| self.closed.names(*uuid, binding.kind))
            {
                self.stale = true;
            }
        }
    }

    /// Counts each of `roots` once more; the closure is redone when one is new.
    fn count(&mut self, roots: &[Root]) {
        for root in roots {
            let count = self.roots.entry(*root).or_insert(0);
            if *count == 0 {
                self.stale = true;
            }
            *count += 1;
        }
    }

    /// Counts each of `roots` once less; the closure is redone when one is named by nothing left.
    fn uncount(&mut self, roots: &[Root]) {
        for root in roots {
            if let Some(count) = self.roots.get_mut(root) {
                *count -= 1;
                if *count == 0 {
                    self.roots.remove(root);
                    self.stale = true;
                }
            }
        }
    }

    /// Closes the roots over `store`'s values.
    fn close(&mut self, store: &AssetStore) {
        let named_by = self
            .roots
            .keys()
            .filter_map(|(holder, asset)| holder.map(|holder| (holder, asset.uuid, asset.kind)))
            .collect();
        let pinned = self
            .pins
            .iter()
            .map(|asset| (asset.uuid, asset.kind))
            .collect();
        let roots = self.roots.keys().map(|(_, asset)| *asset).collect();
        self.closed = Arc::new(NamedSet::closed(named_by, pinned, roots, store));
        self.stale = false;
    }
}

/// Returns the components of `world` naming assets: the registered holders and the declared ones.
fn holders_of(world: &World) -> HashMap<ComponentKey, Holder> {
    let mut holders = HashMap::new();
    for registration in AssetReferenceRegistration::holders() {
        if let ReferenceScan::Component { key, scan_page, .. } = registration.scan {
            let holder = registration.holder;
            holders.insert(key(), Holder::Registered { holder, scan_page });
        }
    }
    for vtable in world.components().iter() {
        if vtable.rust.is_none() && declared_names_assets(world, vtable.key) {
            holders.insert(vtable.key, Holder::Declared);
        }
    }
    holders
}

/// Returns the columns of `page` whose rows can name assets.
fn columns_of(
    page: &ComponentPage,
    holders: &HashMap<ComponentKey, Holder>,
) -> Vec<(ComponentKey, Holder)> {
    page.keys
        .iter()
        .filter_map(|key| holders.get(key).map(|holder| (*key, *holder)))
        .collect()
}

/// Returns when each of `columns` was last written; `None` when one keeps no ticks.
fn summaries_of(page: &ComponentPage, columns: &[(ComponentKey, Holder)]) -> Option<Vec<Tick>> {
    columns
        .iter()
        .map(|(key, _)| page.column_ticks(*key).map(|ticks| ticks.summary))
        .collect()
}

/// Returns what the rows of page `page_id` of `world` name in `columns`.
fn names_of(world: &World, page_id: usize, columns: &[(ComponentKey, Holder)]) -> Vec<Root> {
    let mut names = Vec::new();
    for (key, holder) in columns {
        let mut named = Vec::new();
        let holder = match holder {
            Holder::Registered { holder, scan_page } => {
                scan_page(world, page_id, &mut named);
                Some(*holder)
            }
            Holder::Declared => {
                declared_page_references(world, *key, page_id, &mut named);
                None
            }
        };
        names.extend(named.into_iter().map(|asset| (holder, asset)));
    }
    names
}

#[cfg(test)]
mod tests;
