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

//! A load read and checked, waiting to be committed.

use std::collections::BTreeSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};

use super::component_registration::{Kept, PendingComponent};
use super::record::LoadReport;
use super::scene_record::SceneRecord;
use crate::ecs::{ComponentKey, LoadedHierarchy, RuntimeComponentDecl};

/// A record read and checked, its entities reserved, nothing added yet.
///
/// Hold it only as long as it takes to decide: until it is committed or
/// abandoned, its ids are reserved in the world.
#[must_use = "a prepared load holds reserved ids until it is committed or abandoned"]
pub struct Prepared {
    /// Every recorded entity and the id reserved for it, in record order.
    pub(super) entities: Vec<(PersistentId, EntityId)>,
    /// The id reserved before the load, which giving up does not release.
    pub(super) given: Option<EntityId>,
    pub(super) pages: Vec<PreparedPage>,
    /// Declared components this world keeps in another domain than the file did.
    ///
    /// Attached once the pages are placed, each into its entity's page of the world's domain.
    pub(super) moved: Vec<(EntityId, ComponentKey, Box<dyn PendingComponent>)>,
    /// Each loaded child and its loaded parent, checked for cycles.
    ///
    /// A `Parent` naming an entity outside the record is not kept.
    pub(super) hierarchy: LoadedHierarchy,
    /// The declarations the file describes and the world does not have yet:
    /// registered when the load commits, never before.
    pub(super) register: Vec<RuntimeComponentDecl>,
    pub(super) report: LoadReport,
    /// What holds the reserved ids until the load commits them; dropped
    /// with the load, it gives them back.
    pub(super) hold: ReservationHold,
    /// The generation of the catalogue the load was prepared against.
    pub(super) generation: u64,
    /// What the load was read from, to prepare it again should the world's
    /// components change before it commits.
    ///
    /// `None` only for a load committed under the same borrow of the world it
    /// was prepared with ([`apply`](super::apply::apply), an imprint), which nothing can
    /// change in between.
    pub(super) source: Option<Source>,
    /// The stamps a snapshot's imprints were laid from.
    pub(super) stamps: Vec<(AssetUUID, SceneRecord)>,
    /// The zone it opens, `None` for a load of no zone.
    pub(super) lands: Option<Lands>,
}

impl Prepared {
    /// Returns the id reserved for each entity the load brings, in record order.
    pub(crate) fn reserved(&self) -> Vec<EntityId> {
        self.entities.iter().map(|(_, entity)| *entity).collect()
    }

    /// Returns the generation of the catalogue the load was prepared against.
    ///
    /// Older than [`World::load_catalog`](crate::ecs::World::load_catalog)'s once the world's components changed.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the stamps the imprints of a snapshot were laid from, as they were then.
    ///
    /// What a [`StampSource`](super::StampSource) is to restore once the load
    /// commits. None for a load read from a record.
    pub fn stamps(&self) -> &[(AssetUUID, SceneRecord)] {
        &self.stamps
    }

    /// Takes those [`stamps`](Self::stamps) out, for the load to commit without them.
    pub fn take_stamps(&mut self) -> Vec<(AssetUUID, SceneRecord)> {
        std::mem::take(&mut self.stamps)
    }

    /// Returns whether it opens `zone`, bringing the travellers of its level that `had` does
    /// not hold, and those alone.
    pub fn opens(&self, zone: ZoneId, had: &BTreeSet<PersistentId>) -> bool {
        self.lands.as_ref().is_some_and(|lands| {
            let is_new = lands.brought.iter().all(|one| !had.contains(one));
            lands.zone == zone && is_new && lands.left.iter().all(|one| had.contains(one))
        })
    }

    /// Records what the load was read from, to prepare it again should its
    /// world's components change before it commits.
    pub(super) fn set_source(&mut self, source: Source) {
        self.source = Some(source);
    }

    /// Sets the declarations to register when the load commits.
    pub(super) fn set_register(&mut self, register: Vec<RuntimeComponentDecl>) {
        self.register = register;
    }
}

/// What a load was read from, shared rather than copied.
#[derive(Clone)]
pub(super) enum Source {
    /// A record, kept as it keeps its components.
    Record(Arc<SceneRecord>, Kept),
    /// A snapshot file.
    Snapshot(Arc<khora_core::scene::SceneFile>),
}

/// One page record, read: its signature and, per row, a value per column.
pub(super) struct PreparedPage {
    /// The page's components, sorted as CRPECS keys a page.
    pub(super) signature: Vec<ComponentKey>,
    /// Each row's entity and its values, one per signature component.
    pub(super) rows: Vec<(EntityId, StagedRow)>,
}

/// The zone a load opens, and its level's travellers.
#[derive(Clone)]
pub(super) struct Lands {
    pub(super) zone: ZoneId,
    /// Those it brings.
    pub(super) brought: Vec<PersistentId>,
    /// Those it does not, which the game has had.
    pub(super) left: Vec<PersistentId>,
}

/// One row's values, staged: a value per component of its page.
pub(super) type StagedRow = Vec<(ComponentKey, Box<dyn PendingComponent>)>;
