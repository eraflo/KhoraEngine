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

//! What a zone taken out held, kept for another thread to read.

use std::collections::{BTreeMap, HashMap};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};

use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::entity_store::EntityStore;
use crate::ecs::pages::storage::StorageManager;
use crate::ecs::shared::Shared;
use crate::ecs::world::clock::WorldClock;
use crate::ecs::world::identities::identity::IdentityCell;
use crate::ecs::world::{World, WorldPhoto};
use crate::ecs::{ComponentPage, ComponentRegistry, SemanticDomain};

/// What a zone keeps of the world it left, as it was then.
pub(super) struct Origin {
    pub(super) registry: ComponentRegistry,
    pub(super) clock: WorldClock,
    /// What a reference to nothing names there.
    pub(super) nowhere: Option<EntityId>,
}

/// What a zone taken out held, its columns shared with it.
///
/// Taking it touches no row: [`to_world`](Self::to_world) places them, on any thread.
pub struct ZonePhoto {
    pub(super) zone: ZoneId,
    /// Its entities, each with the identity a save knows it by.
    pub(super) people: Vec<(EntityId, PersistentId)>,
    /// Each page, by the id `rows` names it by.
    pub(super) pages: BTreeMap<u32, ComponentPage>,
    pub(super) rows: Vec<(EntityId, DomainLocations)>,
    pub(super) origin: Origin,
}

impl ZonePhoto {
    /// Returns a world of the zone's entities alone, under the ids they had.
    ///
    /// No value is copied: the world shares the columns of the photo.
    pub fn to_world(&self) -> WorldPhoto {
        let origin = &self.origin;
        let mut storage = StorageManager::new(origin.registry.photo());
        let mut placed = HashMap::new();
        for (page_id, page) in &self.pages {
            placed.insert(*page_id, (storage.put_page(page.clone()), 0));
        }
        let mut living = Vec::with_capacity(self.rows.len());
        for (entity, rows) in &self.rows {
            let rows = rows.moved(|page_id| placed[&page_id]);
            for (domain, _) in rows.iter() {
                storage.domain_bitsets[domain.index()].set(entity.index);
            }
            living.push((*entity, rows));
        }
        let mut identity = IdentityCell::seeded(0);
        identity.get_mut().bind_all(&self.people);
        let entities = EntityStore::holding(self.zone, living, origin.nowhere);
        let clock = origin.clock.clone();
        let mut world = World::holding(Shared::new(entities), storage, identity, clock);
        world.domain_epochs = [origin.clock.tick.0; SemanticDomain::COUNT];
        world.nowhere = origin.nowhere;
        WorldPhoto(world)
    }
}

impl std::fmt::Debug for ZonePhoto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ZonePhoto({:?}, {} entities)",
            self.zone,
            self.people.len()
        )
    }
}
