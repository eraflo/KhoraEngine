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

//! The heart of the CRPECS: the `World` struct.

use std::any::TypeId;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

use khora_core::ecs::entity::EntityId;

use crate::ecs::component_types::component_registry::ComponentRegistry;
use crate::ecs::entity_store::EntityStore;
use crate::ecs::pages::page::PageIndex;
use crate::ecs::pages::split_signature::SplitSignature;
use crate::ecs::pages::storage::StorageManager;
use crate::ecs::shared::Shared;
use crate::ecs::{ComponentBundle, ComponentKey, LayoutPolicy, NewRows, SemanticDomain};

mod clock;
mod column_write;
mod component_access;
mod hierarchy;
mod identities;
mod laid;
mod lost_value;
mod photo;
mod projection;
mod queries;
mod row_moves;
mod rows;
mod runtime;
mod spawn_error;
mod zoning;

pub use column_write::ColumnWriteReport;
pub use component_access::AddComponentError;
pub use component_access::RemoveComponentError;
pub(crate) use hierarchy::children_of;
pub use hierarchy::HierarchyWrite;
pub use identities::directory::EntityDirectory;
pub(crate) use identities::directory::Fates;
pub use laid::{SheetId, WipedSheet};
pub use lost_value::{LossCause, LostValue};
pub use photo::WorldPhoto;
pub use projection::BehaviorComponent;
pub use row_moves::relayout_report::RelayoutReport;
pub use rows::{RowMut, RowRef};
pub use runtime::{RegisterError, RowError, RuntimeComponentDecl};
pub use spawn_error::SpawnError;
pub use zoning::detached_zone::DetachedZone;
pub(crate) use zoning::sleepers::Sleepers;
pub use zoning::zone_photo::ZonePhoto;

/// Source of process-unique [`World::instance_id`] values.
static WORLD_INSTANCE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Returns a [`World::instance_id`] no world of this process has had.
fn next_instance_id() -> u64 {
    WORLD_INSTANCE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The central container for the entire ECS, holding all entities, components, and metadata.
pub struct World {
    /// Manages entity IDs and metadata.
    pub(crate) entities: Shared<EntityStore>,
    /// Manages component storage and pages.
    pub(crate) storage: StorageManager,
    /// Per-domain change epochs, indexed by [`SemanticDomain::index`].
    ///
    /// See the book: concepts/change-detection-formal.md, "Domain epochs".
    domain_epochs: [u64; SemanticDomain::COUNT],
    /// The persistent identity of each live entity that has been given one.
    identity: identities::identity::IdentityCell,
    /// The entity a reference to nothing names, once one is needed — see
    /// [`World::nowhere`].
    nowhere: Option<EntityId>,
    /// Ids a script reserves in its turn, for this world to commit or take
    /// back at the frame's end.
    reserver: std::sync::Arc<khora_core::ecs::EntityReserver>,
    /// Process-unique id of this `World` instance; see [`World::instance_id`].
    instance_id: u64,
    /// The world's clock, the keys observers watch, and each observer's
    /// last-seen tick.
    clock: clock::WorldClock,
    /// The load catalogue last built, rebuilt only once the components
    /// changed.
    load_catalog: std::sync::Mutex<Option<std::sync::Arc<crate::scene::LoadCatalog>>>,
    /// The sheets laid on it, the oldest first.
    laid: Vec<laid::LaidSheet>,
    /// The tick it last went back to a photo at.
    returned_at: crate::ecs::Tick,
    /// Who left with a zone lately.
    departures: zoning::departures::Departures,
}

impl World {
    /// Allocates a new or recycled `EntityId` and reserves its metadata slot.
    fn create_entity(&mut self) -> EntityId {
        // What a script reserved first, so a spawn here never takes an index
        // a reservation already holds.
        self.settle_reservations();
        let entity = if self.entities.has_freed() {
            self.entities.create_entity()
        } else if let Some(ready) = self.reserver.take_ready() {
            // A slot held back for the reserver — left ready by a load or a
            // frame — filled before the store grows. A fresh index a hold
            // gave back from another thread since the settle above has no
            // slot yet: settled now.
            self.settle_reservations();
            self.entities.commit_reserved(ready);
            ready
        } else {
            // A slot past the end of the store: its index claimed from the
            // reserver first, so a reservation made from another thread
            // meanwhile — a load prepared off the frame — never gets it too.
            let entity = EntityId {
                index: self.reserver.claim_fresh(),
                generation: 0,
            };
            self.settle_reservations();
            self.entities.commit_reserved(entity);
            entity
        };
        self.after_allocation();
        entity
    }

    /// Removes the row at `location` by swap, repointing the moved entity's location at it.
    ///
    /// Takes a row, not an entity: whose row it was never matters. A moved
    /// orphan has no location to repoint, and is left for compaction.
    fn remove_from_page(&mut self, location: PageIndex) {
        let page = &mut self.storage.pages[location.page_id as usize];
        if page.entities.is_empty() {
            return;
        }
        // A copy may panic: made before anything moves.
        page.make_own();

        let old_last_row = (page.entities.len() - 1) as u32;
        let moved_entity = page.entities[old_last_row as usize];
        let domain = page.domain;
        self.note_page_changed(location.page_id);

        // Before the row goes: a component whose drop panics unwinds from there.
        // Compared by row, never by entity id: an entity that left this page
        // and came back holds an orphan and a live row here. A dead or recycled
        // owner fails the generation check.
        let moved = (location.row_index != old_last_row)
            .then(|| self.entities.get_metadata_mut(moved_entity))
            .flatten();
        if let Some(metadata) = moved {
            let old_last = PageIndex {
                page_id: location.page_id,
                row_index: old_last_row,
            };
            if metadata.locations.get(domain) == Some(old_last) {
                metadata.locations.insert(domain, location);
            }
        }
        self.storage.pages[location.page_id as usize].swap_remove_row(location.row_index);
    }

    /// Creates a new, empty `World` with pre-registered internal component types.
    pub fn new() -> Self {
        Self::with_identity_seed(khora_core::ecs::PersistentId::random_authored().to_bits())
    }

    /// Creates a new, empty `World` whose created identities are drawn from `seed`.
    ///
    /// Two worlds of the same seed number their entities alike, in the order
    /// they are asked: for a replay, or a test.
    pub fn with_identity_seed(seed: u64) -> Self {
        // What the build registers is the same for every world: it is read once.
        static BLANK: OnceLock<(ComponentRegistry, clock::WorldClock)> = OnceLock::new();
        let (registry, clock) = BLANK.get_or_init(|| {
            let blank = Self::registered();
            (blank.storage.registry, blank.clock)
        });
        let mut world = Self::holding(
            Shared::new(EntityStore::new()),
            StorageManager::new(registry.photo()),
            identities::identity::IdentityCell::seeded(seed),
            clock.clone(),
        );
        // The entity a reference to nothing names exists from the start: a
        // load prepared off the frame names it without touching the world.
        world.nowhere();
        world
    }

    /// Returns a world that knows every component and observer the build registers, and holds
    /// nothing else.
    fn registered() -> Self {
        let mut world = Self::holding(
            Shared::new(EntityStore::new()),
            StorageManager::new(ComponentRegistry::default()),
            identities::identity::IdentityCell::seeded(0),
            clock::WorldClock::default(),
        );
        // Every key a registration watches is observed from the first frame.
        for reg in inventory::iter::<crate::ecs::DataSystemRegistration> {
            for key in reg.observes {
                world.observe(key());
            }
        }
        for reg in inventory::iter::<crate::flow::FlowRegistration> {
            for key in reg.observes {
                world.observe(key());
            }
        }
        // The asset resolver reads the rows of every holder of references written since its last run.
        for registration in crate::assets::AssetReferenceRegistration::holders() {
            if let crate::assets::ReferenceScan::Component { key, .. } = registration.scan {
                world.observe(key());
            }
        }
        for reg in inventory::iter::<crate::ecs::ComponentDomainRegistration> {
            (reg.register)(&mut world);
        }
        world
    }

    /// Returns a world of its own over `entities` and their rows in `storage`.
    ///
    /// No sheet is laid on it, and nothing is reserved, was written or left.
    fn holding(
        entities: Shared<EntityStore>,
        storage: StorageManager,
        identity: identities::identity::IdentityCell,
        clock: clock::WorldClock,
    ) -> Self {
        Self {
            entities,
            storage,
            domain_epochs: [0; SemanticDomain::COUNT],
            identity,
            nowhere: None,
            reserver: std::sync::Arc::new(khora_core::ecs::EntityReserver::new()),
            instance_id: next_instance_id(),
            clock,
            load_catalog: std::sync::Mutex::new(None),
            laid: Vec::new(),
            returned_at: crate::ecs::Tick::default(),
            departures: Default::default(),
        }
    }

    /// Returns the [`SemanticDomain`] a component type was registered with, if any.
    pub fn component_domain(&self, type_id: TypeId) -> Option<SemanticDomain> {
        self.storage.registry.get_domain(type_id)
    }

    /// Returns the [`LayoutPolicy`] a component type is currently stored with.
    ///
    /// `Soa` by default; the layout-adaptation pass may change it.
    pub fn component_layout(&self, type_id: TypeId) -> Option<LayoutPolicy> {
        self.storage.registry.layout_of(type_id)
    }

    /// Returns a component type's access stats as `(query_count, rows_scanned)`.
    ///
    /// Read to drive layout adaptation. See the book: concepts/agdf.md,
    /// "Layer 1 — observe and advise".
    pub fn component_access_stats(&self, type_id: TypeId) -> Option<(u64, u64)> {
        self.storage.registry.access_stats(type_id)
    }

    /// Returns the number of live entities, in O(1).
    ///
    /// The coarse workload size `n` the DCC's cost model fits execution time against.
    pub fn entity_count(&self) -> usize {
        self.entities.alive()
    }

    /// Returns every registered component's `(name, size_bytes, query_count, rows_scanned)`.
    ///
    /// Keyed by the component's short name. See the book: concepts/agdf.md,
    /// "Layer 1 — observe and advise".
    pub fn component_access_snapshot(&self) -> Vec<(String, usize, u64, u64)> {
        self.storage
            .registry
            .access_snapshot()
            .into_iter()
            .map(|(name, size, qc, rows)| (name.to_string(), size, qc, rows))
            .collect()
    }

    /// Returns `domain`'s change epoch: monotone, read in O(1).
    ///
    /// Equal epochs across two reads guarantee the domain's data and its
    /// iteration order are unchanged; a different value means only "possibly
    /// changed". See the book: concepts/change-detection-formal.md, "Domain epochs".
    pub fn domain_epoch(&self, domain: SemanticDomain) -> u64 {
        self.domain_epochs[domain.index()]
    }

    /// Returns the process-unique identifier of this `World` instance.
    ///
    /// A cache key built from [`domain_epoch`](Self::domain_epoch) includes it,
    /// so epochs of two worlds (a fresh one restarts at zero) never compare equal.
    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// Raises `domain`'s epoch to the clock's tick.
    pub(crate) fn bump_domain_epoch(&mut self, domain: SemanticDomain) {
        let epoch = &mut self.domain_epochs[domain.index()];
        *epoch = (*epoch).max(self.clock.tick.0);
    }

    /// Spawns a new entity holding `bundle` and returns its id.
    ///
    /// # Panics
    ///
    /// If a component type of `bundle` is not registered, or `bundle` names one
    /// type twice; [`try_spawn`](Self::try_spawn) returns the error instead.
    /// See the book: concepts/ecs.md, "Registration".
    pub fn spawn<B: ComponentBundle>(&mut self, bundle: B) -> EntityId {
        match self.try_spawn(bundle) {
            Ok(entity) => entity,
            Err(SpawnError::ComponentNotRegistered { component }) => panic!(
                "`{component}` is not registered: derive `Component` with a domain, or register it in `World::new`"
            ),
            Err(SpawnError::ComponentNamedTwice { component }) => {
                panic!("a bundle names `{component}` twice: an entity holds one of each")
            }
        }
    }

    /// Spawns a new entity holding `bundle`, or refuses it before anything is allocated.
    ///
    /// # Errors
    ///
    /// [`SpawnError`] if a component type of `bundle` is not registered, or
    /// `bundle` names one type twice.
    pub fn try_spawn<B: ComponentBundle>(&mut self, bundle: B) -> Result<EntityId, SpawnError> {
        if let Some(component) = B::unregistered(&self.storage.registry) {
            return Err(SpawnError::ComponentNotRegistered { component });
        }
        if let Some(component) = B::repeated() {
            return Err(SpawnError::ComponentNamedTwice { component });
        }
        // Its persistent identity waits until something asks for it.
        let entity_id = self.create_entity();
        self.place(entity_id, bundle);
        Ok(entity_id)
    }

    /// Stores `bundle`, whose components are registered, as the rows of the just-allocated `entity`.
    fn place<B: ComponentBundle>(&mut self, entity: EntityId, bundle: B) {
        // A bundle's components are Rust ones, keyed by their `TypeId`s, in
        // the same order: the signature stays sorted.
        let signature = B::type_ids().into_iter().map(ComponentKey::Rust);
        let placed = self.place_row(entity, signature, |rows| bundle.push_into(rows));
        debug_assert!(placed, "{entity:?} was just allocated");
    }

    /// Returns the column holding `entity`'s component `type_id`, and its row there.
    ///
    /// `None` when the entity is not alive or lacks the component.
    pub(crate) fn component_cell(
        &self,
        entity: EntityId,
        type_id: TypeId,
    ) -> Option<(&dyn crate::ecs::AnyVec, usize)> {
        self.cell(entity, ComponentKey::Rust(type_id))
    }

    /// Returns the column holding `entity`'s component `key`, Rust or declared, and its row there.
    ///
    /// `None` when the entity is not alive or lacks the component.
    pub(crate) fn cell(
        &self,
        entity: EntityId,
        key: ComponentKey,
    ) -> Option<(&dyn crate::ecs::AnyVec, usize)> {
        let (id, metadata) = self.entities.get(entity.index as usize)?;
        if *id != entity {
            return None;
        }
        let domain = self.storage.registry.domain_of(key)?;
        let location = metadata.as_ref()?.locations.get(domain)?;
        self.storage
            .pages
            .get(location.page_id as usize)?
            .cell(key, location.row_index as usize)
    }

    /// Returns where each of `entity`'s rows is, a domain at a time; none when it is not alive.
    pub(crate) fn rows_of(&self, entity: EntityId) -> impl Iterator<Item = PageIndex> + '_ {
        let slot = self.entities.get(entity.index as usize);
        let metadata = slot
            .filter(|(id, _)| *id == entity)
            .and_then(|(_, metadata)| metadata.as_ref());
        let locations = metadata
            .into_iter()
            .flat_map(|alive| alive.locations.iter());
        locations.map(|(_, location)| location)
    }

    /// Writes one row for `entity` in each domain `signature` names a component of.
    ///
    /// `signature` holds sorted, deduped keys of registered components, and
    /// `push` pushes exactly one value into each one's column; an empty one
    /// writes nothing. Returns `false`, touching nothing, when `entity` is not
    /// alive, a key is not registered, or the entity already has a row in one
    /// of those domains.
    pub(crate) fn place_row(
        &mut self,
        entity: EntityId,
        signature: impl IntoIterator<Item = ComponentKey>,
        push: impl FnOnce(&mut NewRows<'_>),
    ) -> bool {
        let Some(split) = SplitSignature::of(&self.storage.registry, signature) else {
            return false;
        };
        match self.entities.get(entity.index as usize) {
            Some((id, Some(metadata)))
                if *id == entity && split.domains().all(|d| !metadata.locations.contains(d)) => {}
            _ => return false,
        }

        let zone = self.zone_of(entity);
        let mut taken = [None; SemanticDomain::COUNT];
        for domain in split.domains() {
            let columns = &split.columns[domain.index()];
            let page_id = self.storage.find_or_create_page(domain, columns, zone);
            taken[domain.index()] = Some(page_id);
            for &key in &split.markers[domain.index()] {
                self.storage.make_marker(page_id, key);
            }
        }
        let storage = &mut self.storage;
        let mut rows = NewRows::new(&mut storage.pages, taken, &split.markers, &storage.registry);
        push(&mut rows);
        let placed = rows.complete(entity, &self.clock.observed, self.clock.tick);
        for domain in split.domains() {
            let Some(location) = placed[domain.index()] else {
                continue;
            };
            self.note_page_changed(location.page_id);
            self.point_at(entity, domain, location);
        }
        true
    }

    /// Returns whether row `row` of page `page_id` is `entity`'s own row in the page's domain.
    ///
    /// A migration leaves the old row in place until compaction, still naming
    /// its entity: only the row the entity's location names is real. A dead
    /// entity's row is never live, even once its index is recycled.
    #[inline]
    pub(crate) fn is_live_row(&self, entity: EntityId, page_id: u32, row: usize) -> bool {
        let Some((id, Some(metadata))) = self.entities.get(entity.index as usize) else {
            return false;
        };
        let domain = self.storage.pages[page_id as usize].domain;
        *id == entity
            && metadata
                .locations
                .get(domain)
                .is_some_and(|at| at.page_id == page_id && at.row_index as usize == row)
    }

    /// Returns whether `entity_id` names a live entity, generation included.
    ///
    /// An index is recycled, so a handle kept across frames may name another
    /// entity than the one it was made for; this tells the two apart.
    pub fn contains(&self, entity_id: EntityId) -> bool {
        match self.entities.get(entity_id.index as usize) {
            Some((id_in_world, metadata_slot)) => {
                id_in_world.generation == entity_id.generation && metadata_slot.is_some()
            }
            None => false,
        }
    }

    /// Despawns an entity, removing all its components and freeing its index for reuse.
    ///
    /// Returns `false`, touching nothing, if `entity_id` is not alive at its generation.
    pub fn despawn(&mut self, entity_id: EntityId) -> bool {
        if !self.contains(entity_id) {
            return false;
        }
        // A copy may panic: made while the entity still stands.
        if let Some((_, Some(metadata))) = self.entities.get(entity_id.index as usize) {
            for (_, location) in metadata.locations.iter() {
                self.storage.pages[location.page_id as usize].make_own();
            }
        }
        let zone = self.zone_of(entity_id);
        let laid = self.laid.iter().map(laid::LaidSheet::entities);
        let Some(metadata) = self.entities.despawn(entity_id, laid) else {
            return false;
        };
        self.forget_identity(entity_id);

        let locations = metadata.locations;
        for (domain, location) in locations.iter() {
            self.storage.lose_row(location.page_id, zone);
            self.storage.domain_bitsets[domain.index()].clear(entity_id.index);
        }
        let mut rows = locations.iter().map(|(_, location)| location);
        let removed = catch_unwind(AssertUnwindSafe(|| {
            for location in rows.by_ref() {
                self.remove_from_page(location);
            }
        }));
        if let Err(panic) = removed {
            // A component's drop panicked: the rows of the domains not
            // reached yet are left for compaction, never live on a clean page.
            for location in rows {
                self.orphan_row(location.page_id);
            }
            resume_unwind(panic);
        }
        true
    }

    /// Returns an iterator over all currently living `EntityId`s in the world.
    pub fn iter_entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.entities
            .iter()
            .filter_map(|(id, metadata_opt)| metadata_opt.as_ref().map(|_| *id))
    }
}

impl Default for World {
    /// Creates a new, empty `World` via `World::new()`.
    fn default() -> Self {
        Self::new()
    }
}
