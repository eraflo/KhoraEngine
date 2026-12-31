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

//! One side of a comparison, read an entity at a time: a record, or a world.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::hierarchy::{named_by, PARENT};
use crate::ecs::{Parent, World};
use crate::scene::capture::{as_record, scene_entities, world_in_tree_order};
use crate::scene::capture::{SaveError, SessionValues};
use crate::scene::component_registration::Kept;
use crate::scene::elsewhere::Elsewhere;
use crate::scene::pages::{component, components_of, Components};
use crate::scene::record::{Record, ReportEntry};
use crate::scene::saved_rows::SavedRows;
use crate::scene::scene_record::SceneRecord;

/// An entity's components, sorted by name, borrowed or made for the reader.
pub(super) type Held<'a> = Vec<(&'a str, Cow<'a, Record>)>;

/// One side of a comparison: its entities, and what each holds.
pub(super) trait Side {
    /// Why an entity could not be read.
    type Error;

    /// Returns the entities, in capture order.
    fn entities(&self) -> &[PersistentId];

    /// Returns the components of `id`, sorted by name; none for one it does not have.
    fn components(&mut self, id: PersistentId) -> Result<Held<'_>, Self::Error>;

    /// Returns the entity `id` hangs from, `None` when this side does not have it.
    fn parent(&self, id: PersistentId) -> Option<PersistentId>;
}

/// A record, its components found by entity.
pub(super) struct RecordSide<'r> {
    entities: &'r [PersistentId],
    components: HashMap<PersistentId, Components<'r>>,
}

impl<'r> RecordSide<'r> {
    pub(super) fn new(record: &'r SceneRecord) -> Self {
        let mut components = components_of(record);
        for held in components.values_mut() {
            held.sort_by_key(|(name, _)| *name);
        }
        Self {
            entities: &record.entities,
            components,
        }
    }
}

impl Side for RecordSide<'_> {
    type Error = Infallible;

    fn entities(&self) -> &[PersistentId] {
        self.entities
    }

    fn components(&mut self, id: PersistentId) -> Result<Held<'_>, Infallible> {
        let held = self.components.get(&id).into_iter().flatten();
        Ok(held
            .map(|(name, value)| (*name, Cow::Borrowed(&***value)))
            .collect())
    }

    fn parent(&self, id: PersistentId) -> Option<PersistentId> {
        named_by(component(self.components.get(&id)?, PARENT)?)
    }
}

/// A world, each entity written as a record when it is asked for.
pub(in crate::scene) struct WorldSide<'w> {
    world: &'w World,
    entities: Vec<PersistentId>,
    by_id: HashMap<PersistentId, EntityId>,
    rows: SavedRows<'w>,
    session: SessionValues<'w>,
}

impl<'w> WorldSide<'w> {
    /// Returns a running `world` as a game save keeps it, reporting in `left_out` what it cannot.
    ///
    /// An entity not in it is named as `elsewhere` knows it.
    pub(in crate::scene) fn playing(
        world: &'w World,
        elsewhere: Option<&'w Elsewhere<'w>>,
        left_out: &'w mut Vec<ReportEntry>,
    ) -> Result<Self, SaveError> {
        let entities = world_in_tree_order(world);
        let session = SessionValues::LeftOut(left_out);
        let mut side = Self::of(world, &entities, Kept::Game, session)?;
        if let Some(elsewhere) = elsewhere {
            side.rows = side.rows.naming(|entity| elsewhere.id_of(entity));
        }
        Ok(side)
    }

    /// Returns a level read into `world`, every value kept.
    ///
    /// The entities of `outside` are in it for its values to name them alone.
    pub(in crate::scene) fn level(
        world: &'w World,
        outside: &[PersistentId],
    ) -> Result<Self, SaveError> {
        let mut entities = scene_entities(world);
        if outside.is_empty() {
            return Self::of(world, &entities, Kept::Scene, SessionValues::Kept);
        }
        let outside: HashSet<PersistentId> = outside.iter().copied().collect();
        let is_outside = |id: &PersistentId| outside.contains(id);
        entities.retain(|entity| {
            !world
                .persistent_id(*entity)
                .is_some_and(|id| is_outside(&id))
        });
        let mut side = Self::of(world, &entities, Kept::Scene, SessionValues::Kept)?;
        let named = move |entity| {
            world
                .persistent_id(entity)
                .filter(|id| outside.contains(id))
        };
        side.rows = side.rows.naming(named);
        Ok(side)
    }

    fn of(
        world: &'w World,
        entities: &[EntityId],
        kept: Kept,
        session: SessionValues<'w>,
    ) -> Result<Self, SaveError> {
        let (rows, ids) = SavedRows::of(world, entities, None, kept)?;
        Ok(Self {
            world,
            by_id: ids.iter().copied().zip(entities.iter().copied()).collect(),
            entities: ids,
            rows,
            session,
        })
    }
}

impl Side for WorldSide<'_> {
    type Error = SaveError;

    fn entities(&self) -> &[PersistentId] {
        &self.entities
    }

    fn components(&mut self, id: PersistentId) -> Result<Held<'_>, SaveError> {
        let Some(&entity) = self.by_id.get(&id) else {
            return Ok(Held::new());
        };
        let mut written = Vec::new();
        for at in self.world.rows_of(entity) {
            let at = (at.page_id as usize, at.row_index as usize);
            self.rows
                .write_row(at, entity, &mut self.session, &mut as_record, &mut written)?;
        }
        written.sort_by_key(|(saved, _)| saved.name());
        Ok(written
            .into_iter()
            .map(|(saved, value)| (saved.name(), Cow::Owned(value)))
            .collect())
    }

    fn parent(&self, id: PersistentId) -> Option<PersistentId> {
        let parent = self.world.get::<Parent>(*self.by_id.get(&id)?)?;
        self.rows.id_of(parent.0)
    }
}
