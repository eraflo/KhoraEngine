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

//! A photo of a world: what it held at one moment, shared with it until it writes.

use std::ops::Deref;
use std::sync::{Arc, Mutex};

use khora_core::ecs::EntityReserver;

use super::World;
use crate::ecs::storage::StorageManager;

/// What a [`World`] held at one moment, read as a `&World`, on any thread.
///
/// It shares the world's columns until the world writes one.
/// See the book: concepts/saves.md, "A photo of the world".
pub struct WorldPhoto(pub(super) World);

impl World {
    /// Returns a photo of this world, each live entity having its persistent identity.
    ///
    /// No value is copied. The next write to a column copies that column, if
    /// the photo still holds it then.
    pub fn photo(&mut self) -> WorldPhoto {
        self.identify_all();
        let storage = self.storage.photo();
        WorldPhoto(self.as_now(storage))
    }

    /// Returns another world holding what this one does, under the same ids.
    ///
    /// Each live entity has its persistent identity in both. Columns shared with a photo stay
    /// shared; those this world alone holds are copied.
    pub(crate) fn another(&self) -> World {
        self.identify_all();
        let mut world = self.as_now(self.storage.another());
        world.after_allocation();
        world
    }

    /// Returns a world as this one is now, its rows those of `storage`; no sheet is laid on it.
    fn as_now(&self, storage: StorageManager) -> World {
        World {
            entities: self.entities.clone(),
            storage,
            domain_epochs: self.domain_epochs,
            identity: self.identity.photo(),
            nowhere: self.nowhere,
            // Its own: what is reserved in one of the two is not in the other.
            reserver: Arc::new(EntityReserver::new()),
            instance_id: super::next_instance_id(),
            clock: self.clock.clone(),
            load_catalog: Mutex::new(None),
            laid: Vec::new(),
            returned_at: self.returned_at,
            departures: Default::default(),
        }
    }
}

impl WorldPhoto {
    /// Returns a world of its own holding what the photo does, under the same ids.
    ///
    /// No value is copied: it shares the photo's columns until it writes one.
    pub fn to_world(&self) -> World {
        self.0.another()
    }
}

impl Deref for WorldPhoto {
    type Target = World;

    fn deref(&self) -> &World {
        &self.0
    }
}

impl std::fmt::Debug for WorldPhoto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WorldPhoto({} entities)", self.0.entity_count())
    }
}
