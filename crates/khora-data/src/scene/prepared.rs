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

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};

use super::component_registration::{Kept, PendingComponent};
use super::load_catalog::LoadCatalog;
use super::record::LoadReport;
use super::scene_record::SceneRecord;
use crate::ecs::{
    ComponentKey, ComponentRegistry, LooseRows, RowsBuilder, RuntimeComponentDecl, SemanticDomain,
};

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
    pub(super) rows: Rows,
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

    /// Returns the load with its pages built, for the frame it lands in only to put them in.
    ///
    /// One that registers a declaration is built as it commits: `catalog` lacks the component.
    pub(super) fn built(mut self, catalog: &LoadCatalog) -> Self {
        if self.register.is_empty() {
            let rows = std::mem::replace(&mut self.rows, Rows::Staged(Vec::new()));
            self.rows = Rows::Built(rows.on_pages(&self.entities, catalog.components()));
        }
        self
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

/// The components of a load's entities, their hierarchy included.
pub(super) enum Rows {
    /// Read, in the order the file lists them.
    Staged(Vec<StagedCell>),
    /// On pages, ready to land.
    Built(LooseRows),
}

impl Rows {
    /// Returns the rows of `entities` on pages of `components`, built if they are not yet.
    ///
    /// A page takes its rows in the order the file has them, so saving the scene again keeps
    /// it.
    pub(super) fn on_pages(
        self,
        entities: &[(PersistentId, EntityId)],
        components: &ComponentRegistry,
    ) -> LooseRows {
        let staged = match self {
            Self::Staged(staged) => staged,
            Self::Built(built) => return built,
        };
        // One row per entity and domain, whichever pages of the file hold its components.
        let mut row_of: HashMap<(EntityId, SemanticDomain), usize> = HashMap::new();
        let mut rows: Vec<(EntityId, StagedRow)> = Vec::new();
        for (entity, key, value) in staged {
            let Some(domain) = components.domain_of(key) else {
                log::error!("a loaded {key:?} is not registered: {entity:?} goes without");
                continue;
            };
            let row = *row_of.entry((entity, domain)).or_insert_with(|| {
                rows.push((entity, Vec::new()));
                rows.len() - 1
            });
            rows[row].1.push((key, value));
        }
        let mut builder = RowsBuilder::new(components, entities.iter().map(|(_, entity)| *entity));
        for (entity, mut row) in rows {
            row.sort_unstable_by_key(|(key, _)| *key);
            let keys: Vec<ComponentKey> = row.iter().map(|(key, _)| *key).collect();
            builder.add(entity, keys, |columns| {
                for (key, value) in row {
                    if let Some(column) = columns.column_mut(key) {
                        value.push_into(column);
                    }
                }
            });
        }
        builder.finish()
    }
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

/// One component read: whose, which, and its value.
pub(super) type StagedCell = (EntityId, ComponentKey, Box<dyn PendingComponent>);

/// The components of one row, each with its value.
pub(super) type StagedRow = Vec<(ComponentKey, Box<dyn PendingComponent>)>;
