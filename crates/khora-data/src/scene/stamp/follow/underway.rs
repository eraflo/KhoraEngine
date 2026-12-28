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

//! The one follow under way, and the world it was filed for.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::lane::Lease;

use super::super::super::load_catalog::LoadCatalog;
use super::super::membership::outermost;
use super::super::StampRevisions;
use crate::ecs::World;

/// The one follow under way: the revisions take another once it is dropped.
pub(in crate::scene::stamp) struct Underway {
    pub(in crate::scene::stamp) revisions: Arc<StampRevisions>,
    /// The generation of the revisions it was filed at.
    pub(in crate::scene::stamp) generation: u64,
    /// The changes noted so far, whatever the file.
    pub(in crate::scene::stamp) noted: u64,
    pub(in crate::scene::stamp) world: FiledFor,
}

impl Underway {
    /// Returns the lease on the world's components and the revisions, as they were when it was filed.
    ///
    /// It keeps no follow under way: it may outlive the one it was taken from.
    pub(super) fn lease(&self) -> Lease {
        let components = Arc::clone(&self.world.components);
        let read_against = self.world.catalog.generation();
        let revisions = Arc::clone(&self.revisions);
        let filed_at = self.generation;
        Lease::new(move || {
            components.load(Ordering::Acquire) == read_against && revisions.generation() == filed_at
        })
    }
}

impl Drop for Underway {
    fn drop(&mut self) {
        self.revisions.follow_ended();
    }
}

/// What a follow knows of the world it was filed for.
pub(in crate::scene::stamp) struct FiledFor {
    pub(super) id: u64,
    pub(super) catalog: Arc<LoadCatalog>,
    /// The generation of its components, as it moves.
    components: Arc<AtomicU64>,
    /// The stamps with an imprint that is part of no other.
    pub(super) outermost: BTreeSet<AssetUUID>,
}

impl FiledFor {
    /// Returns what a follow knows of `world`, whose imprints of a stamp `is_known` refuses are left out.
    pub(in crate::scene::stamp) fn of(world: &World, is_known: impl Fn(AssetUUID) -> bool) -> Self {
        Self {
            id: world.instance_id(),
            catalog: world.load_catalog(),
            components: world.catalog_generation(),
            outermost: outermost(world, is_known).map(|(_, stamp)| stamp).collect(),
        }
    }
}
