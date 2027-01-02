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

//! Placing a stamp in a running world, as an imprint linked to it.

use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::super::apply::{apply, prepare_given, readings, Identity, LoadFailure};
use super::super::component_registration::Kept;
use super::super::load::ties::Ties;
use super::super::scene_record::{ImprintRecord, SceneRecord};
use super::super::session_only_read::SessionOnlyRead;
use super::super::sheet::Sheet;
use super::{expand, StampSource};
use crate::ecs::World;

/// Brings `stamp` into `world` as a new linked imprint and returns its root.
///
/// The root takes a fresh authored id; members take ids derived from it.
///
/// # Errors
/// The stamp cannot be expanded; `world` is then left as it was.
pub fn lay_stamp(
    world: &mut World,
    stamp: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<EntityId, LoadFailure> {
    let root = PersistentId::random_authored();
    let expanded = expand(&one_imprint(root, stamp), stamps)?;
    apply(world, &expanded, Identity::Keep)?;
    world
        .entity_with_id(root)
        .ok_or_else(|| LoadFailure::new(format!("the stamp {stamp} brought no root")))
}

/// Brings `stamp` into `world` as a new linked imprint rooted at the reserved `entity`.
///
/// The root takes a fresh created identity, its members ids within it.
/// Returns every entity of the imprint, in the stamp's order.
///
/// # Errors
/// `entity` is not an id the world's reserver handed out and nothing committed,
/// or the stamp cannot be expanded. `world` is then left as it was.
pub fn lay_stamp_at(
    world: &mut World,
    entity: EntityId,
    stamp: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<Vec<EntityId>, LoadFailure> {
    world.settle_reservations();
    let reserved = world.nowhere_entity() != Some(entity)
        && !world.contains(entity)
        && world.reserver().is_handed(entity);
    if !reserved {
        return Err(LoadFailure::new(format!(
            "{entity:?} is no id this world reserved for a spawn"
        )));
    }
    // A created identity, as every entity the game brings into being has.
    let root = world.next_created_id();
    let expanded = expand(&one_imprint(root, stamp), stamps)?;
    let ties = Ties {
        given: HashMap::from([(root, entity)]),
        elsewhere: None,
    };
    let (catalog, hold) = readings(world, expanded.entities.len());
    let refused = SessionOnlyRead::Refused;
    let prepared = prepare_given(&catalog, hold, &expanded, Kept::Scene, ties, refused)?;
    let made = prepared.reserved();
    prepared.commit(world, Identity::Keep);
    world.count_created_ids();
    // Committed: no spawn may take it again, and the frame's end does not
    // give it back.
    world.reserver().take_handed(entity);
    Ok(made)
}

/// Returns a record holding only an unchanged imprint of `stamp` rooted at `root`.
pub(super) fn one_imprint(root: PersistentId, stamp: AssetUUID) -> SceneRecord {
    SceneRecord {
        declared: Vec::new(),
        entities: vec![root],
        pages: Vec::new(),
        imprints: vec![ImprintRecord {
            root,
            stamp,
            sheet: Sheet::default(),
        }],
    }
}
