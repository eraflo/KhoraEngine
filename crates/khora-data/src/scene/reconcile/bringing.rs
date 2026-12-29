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

//! Everything a reconciliation writes into a world, read and ready.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold};

use super::super::apply::StagedRow;
use super::super::component_registration::PendingComponent;
use super::super::record::{LoadReport, ReportEntry, ReportKind};
use super::super::sheet::PARENT;
use crate::ecs::{Children, ComponentKey, Parent, World};

/// What a reconciliation writes into a world, read whole before the first write.
#[derive(Default)]
pub(in crate::scene) struct Bringing {
    /// The entities to make: the id reserved for each, its identity and its components.
    pub(super) made: Vec<(EntityId, PersistentId, StagedRow)>,
    /// The components to give, or to write over.
    pub(super) given: Vec<(EntityId, Box<dyn PendingComponent>)>,
    /// The components to take away.
    pub(super) taken: Vec<(EntityId, ComponentKey)>,
    /// The entities to hang elsewhere, a parent before its children.
    pub(super) hung: Vec<(EntityId, Option<EntityId>)>,
    /// The entities to destroy.
    pub(super) lost: Vec<EntityId>,
    /// The parents whose children take an order, with that order.
    pub(super) ordered: Vec<(EntityId, Vec<EntityId>)>,
    /// What was adapted, on the world's own identities.
    pub(super) report: LoadReport,
}

impl Bringing {
    /// Writes it all into `world`, whose ids `hold` reserved, and returns what was adapted.
    pub(in crate::scene) fn write(self, world: &mut World, hold: &ReservationHold) -> LoadReport {
        for (entity, id, row) in self.made {
            if !world.commit_held(hold, &[entity]) {
                log::error!("an entity to make has an id, {entity:?}, that was not held for it");
                continue;
            }
            if world.entity_with_id(id).is_none() {
                world.set_persistent_id(entity, id);
            } else {
                world.assign_created_id(entity);
            }
            let mut keys: Vec<ComponentKey> = row.iter().map(|(key, _)| *key).collect();
            keys.sort();
            let placed = world.place_row(entity, keys, |target| {
                for (key, value) in row {
                    if let Some(column) = target.column_mut(key) {
                        value.push_into(column);
                    }
                }
            });
            if !placed {
                log::error!("the components of {entity:?} could not be placed");
            }
        }
        for (entity, key) in self.taken {
            world.remove_component_by_key(entity, key);
        }
        for (entity, value) in self.given {
            if let Err(error) = value.replace(world, entity) {
                log::error!("a component could not be written on {entity:?}: {error}");
            }
        }
        // All let go first: two that swap places would each refuse the other.
        for (entity, _) in &self.hung {
            world.set_parent(*entity, None);
        }
        for (entity, parent) in self.hung {
            if parent.is_some() && !world.set_parent(entity, parent) {
                log::error!("{entity:?} could not be hung from {parent:?}");
            }
        }
        for entity in self.lost {
            world.set_parent(entity, None);
            world.despawn(entity);
        }
        for (parent, order) in self.ordered {
            put_in_order(world, parent, &order);
        }
        self.report
    }
}

/// Returns whether only the scene as a whole says how `bringings` hang in `world`.
///
/// One undid a move to close no loop, which another imprint's part may be on; or the
/// moves of two close one together. Which move gives way is a matter of the scene's order.
pub(in crate::scene) fn are_for_the_whole_scene(world: &World, bringings: &[&Bringing]) -> bool {
    let undone = |entry: &ReportEntry| {
        entry.kind == ReportKind::MergeRefused && entry.component.as_deref() == Some(PARENT)
    };
    let mut said = bringings.iter().flat_map(|each| &each.report.entries);
    if said.any(undone) {
        return true;
    }
    let hung = bringings.iter().flat_map(|bringing| &bringing.hung);
    let hung: HashMap<EntityId, Option<EntityId>> = hung.copied().collect();
    let parent_of = |entity: EntityId| match hung.get(&entity) {
        Some(parent) => *parent,
        None => world.get::<Parent>(entity).map(|parent| parent.0),
    };
    // Those a root is above.
    let mut settled = HashSet::new();
    for start in hung.keys() {
        let mut chain = HashSet::new();
        let mut at = Some(*start);
        while let Some(entity) = at.filter(|entity| !settled.contains(entity)) {
            if !chain.insert(entity) {
                return true;
            }
            at = parent_of(entity);
        }
        settled.extend(chain);
    }
    false
}

/// Puts the children of `parent` in `order`, one it does not list after the others.
fn put_in_order(world: &mut World, parent: EntityId, order: &[EntityId]) {
    let Some(mut children) = world.get_mut::<Children>(parent) else {
        return;
    };
    let rank = |child: &EntityId| {
        order
            .iter()
            .position(|listed| listed == child)
            .unwrap_or(order.len())
    };
    if !children.0.is_sorted_by_key(rank) {
        children.0.sort_by_key(rank);
    }
}
