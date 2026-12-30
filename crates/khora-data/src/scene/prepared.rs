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

use super::away::Away;
use super::component_registration::{Kept, PendingComponent};
use super::elsewhere::{Named, SheetNames};
use super::lands::{Lands, Part};
use super::load_catalog::LoadCatalog;
use super::record::LoadReport;
use super::scene_record::SceneRecord;
use crate::ecs::{
    ComponentKey, ComponentRegistry, LooseRows, RowsBuilder, RuntimeComponentDecl, SemanticDomain,
    Sleepers, World,
};

/// A record read and checked, its entities reserved, nothing added yet.
///
/// Hold it only as long as it takes to decide: until it is committed or
/// abandoned, its ids are reserved in the world.
#[must_use = "a prepared load holds reserved ids until it is committed or abandoned"]
pub struct Prepared {
    /// Every recorded entity and the id reserved for it, in record order.
    pub(super) entities: Vec<(PersistentId, EntityId)>,
    /// The ids held back before the load, which giving up does not release.
    pub(super) given: Vec<EntityId>,
    /// Who its values name that it does not bring, as the world had them.
    pub(super) named: Vec<Named>,
    /// Those it brings that are asleep, under the ids they sleep under.
    pub(super) woken: Vec<EntityId>,
    /// The number the entities of the zone it opens sleep under.
    pub(super) wakes: Option<u64>,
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
    /// `None` for a load committed under the same borrow of the world it was
    /// prepared with ([`apply`](super::apply::apply), an imprint), which nothing can
    /// change in between, and for one [`without_source`](Self::without_source).
    pub(super) source: Option<Source>,
    /// The stamps a snapshot's imprints were laid from.
    pub(super) stamps: Vec<(AssetUUID, SceneRecord)>,
    /// Whom it brings that came from a level they are away from, as that level had them.
    pub(super) away: Vec<Arc<Away>>,
    /// Those of other levels it brings for the first time, their holder being there.
    pub(super) newcomers: Vec<PersistentId>,
    /// Those it leaves asleep until the one they hang from, gone elsewhere, is there.
    pub(super) waiting: Vec<(EntityId, PersistentId)>,
    pub(super) lands: Lands,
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

    /// Returns those it brings that are away from the level they came from, as it had them.
    pub fn away(&self) -> &[Arc<Away>] {
        &self.away
    }

    /// Returns whether it opens `zone`, bringing the travellers of its level that `had` does
    /// not hold, and those alone.
    pub fn opens(&self, zone: ZoneId, had: &BTreeSet<PersistentId>) -> bool {
        let Lands::Opening(opening) = &self.lands else {
            return false;
        };
        let is_new = opening.brought.iter().all(|one| !had.contains(one));
        opening.zone == zone && is_new && opening.left.iter().all(|one| had.contains(one))
    }

    /// Returns whether all it was bound to outside itself is in `world` as it was.
    ///
    /// Each name says the same entity, those it wakes are asleep still, and no one else has
    /// the identity of a newcomer of another level, or of one it has wait.
    /// A load that does not is prepared again as it commits.
    pub fn binds_as_now(&self, world: &World) -> bool {
        let are_asleep = self.woken.iter().all(|entity| world.is_asleep(*entity));
        let is_new = |id: &PersistentId| {
            let holder = world.holder_of(*id);
            holder.is_none_or(|one| self.woken.contains(&one))
        };
        let is_to_wait = |(entity, id): &(EntityId, PersistentId)| {
            let holder = world.holder_of(*id);
            holder.map_or(!world.is_asleep(*entity), |one| {
                one == *entity && world.is_asleep(one)
            })
        };
        are_asleep
            && self.newcomers.iter().all(is_new)
            && self.waiting.iter().all(is_to_wait)
            && world.are_known_as(&self.named)
    }

    /// Returns the load without what it was read from, which is let go of here, not where it lands.
    ///
    /// For a load prepared anew off the frame when the world changed: committed into a world
    /// that did, it adds nothing.
    pub fn without_source(mut self) -> Self {
        self.source = None;
        self
    }

    /// Returns the load with its pages built, for the frame it lands in only to put them in.
    ///
    /// One that registers a declaration is built as it commits: `catalog` lacks the component.
    pub(super) fn built(mut self, catalog: &LoadCatalog) -> Self {
        if self.register.is_empty() {
            let rows = std::mem::replace(&mut self.rows, Rows::Staged(Vec::new()));
            // Which zone is the active one is known where it lands.
            let parts = self.lands.parts(&self.entities, None);
            self.rows = Rows::Built(rows.on_pages(&parts, catalog.components()));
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
    /// What a zone, or a whole game, is read from.
    Zone(ZoneRead),
    /// A snapshot file.
    Snapshot(Arc<khora_core::scene::SceneFile>),
}

/// What a zone opens from, once its sheet is laid over its level; or a game, all its parts.
#[derive(Clone)]
pub(super) struct ZoneRead {
    pub(super) record: Arc<SceneRecord>,
    pub(super) kept: Kept,
    /// Its entities asleep.
    pub(super) sleepers: Option<Sleepers>,
    /// Those of them, and of its level, that wait for one gone elsewhere.
    pub(super) waiting: Vec<PersistentId>,
    /// Whom its sheet names by a name of their own.
    pub(super) names: SheetNames,
}

/// The components of a load's entities, their hierarchy included.
pub(super) enum Rows {
    /// Read, in the order the file lists them.
    Staged(Vec<StagedCell>),
    /// On pages, ready to land, those of each part of the load apart.
    Built(Vec<LooseRows>),
}

impl Rows {
    /// Returns the rows of each of `parts` on pages of `components`, built if they are not yet.
    ///
    /// A page takes its rows in the order the file has them, so saving the scene again keeps
    /// it.
    pub(super) fn on_pages(
        self,
        parts: &[Part<'_>],
        components: &ComponentRegistry,
    ) -> Vec<LooseRows> {
        let staged = match self {
            Self::Staged(staged) => staged,
            Self::Built(built) => return built,
        };
        let mut split = vec![staged];
        if parts.len() > 1 {
            let of = |(at, (_, part)): (usize, &Part<'_>)| {
                let ids: Vec<_> = part.iter().map(|(_, entity)| (*entity, at)).collect();
                ids
            };
            let part_of: HashMap<EntityId, usize> = parts.iter().enumerate().flat_map(of).collect();
            let staged = std::mem::take(&mut split[0]);
            split.resize_with(parts.len(), Vec::new);
            for cell in staged {
                split[part_of[&cell.0]].push(cell);
            }
        }
        let parts = parts.iter().zip(split);
        parts
            .map(|((_, entities), staged)| on_pages(staged, entities, components))
            .collect()
    }
}

/// One component read: whose, which, and its value.
pub(super) type StagedCell = (EntityId, ComponentKey, Box<dyn PendingComponent>);

/// The components of one row, each with its value.
pub(super) type StagedRow = Vec<(ComponentKey, Box<dyn PendingComponent>)>;

/// Returns the rows of `entities`, of the components `staged`, on pages of `components`.
fn on_pages(
    staged: Vec<StagedCell>,
    entities: &[(PersistentId, EntityId)],
    components: &ComponentRegistry,
) -> LooseRows {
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
