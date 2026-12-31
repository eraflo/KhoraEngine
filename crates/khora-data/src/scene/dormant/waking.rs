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

//! Having a save say again what those asleep in the world kept.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::asleep::own_sheet;
use super::keeper_of;
use super::ordering::settle_orders;
use super::portion::{forget_the_parent, give, parent_told, put_back, retain, taken_out};
use crate::ecs::{Dormant, Parent, World};
use crate::scene::capture::world_in_tree_order;
use crate::scene::sheet::{parent_to, Children, Sheet, PARENT};
use crate::scene::{CompactEncoding, SaveError, SaveRecord, SceneEncoding, SceneRecord};

/// Has `save`, captured from `world`, hold what each one asleep there kept, in its place.
///
/// Each is under its parent of today, if it was given another; `below` is their level, and
/// `is_awake` says who lives, here or elsewhere. Returns the keepers, taken off the save.
///
/// # Errors
///
/// What one kept cannot be read.
pub(in crate::scene) fn woken(
    save: &mut SaveRecord,
    world: &World,
    below: &SceneRecord,
    is_awake: impl Fn(PersistentId) -> bool,
) -> Result<HashSet<PersistentId>, SaveError> {
    let mut asleep = Vec::new();
    for (entity, dormant) in world.query::<(EntityId, &Dormant)>() {
        asleep.extend(world.persistent_id(entity).map(|id| (id, entity, dormant)));
    }
    let mut keepers = HashSet::new();
    if asleep.is_empty() {
        return Ok(keepers);
    }
    // Whatever order the pages have them in.
    asleep.sort_unstable_by_key(|(id, ..)| *id);
    let mut listed = save.sheet.drawn.entities.clone();
    let made: HashSet<PersistentId> = listed.iter().copied().collect();
    let ids: HashSet<PersistentId> = asleep.iter().map(|(id, ..)| *id).collect();
    let mut said = taken_out(save, |id| ids.contains(&id).then_some(id));
    let mut sleepers = Vec::new();
    for (id, entity, dormant) in asleep {
        let mut said = said.remove(&id).unwrap_or_default();
        let kept = CompactEncoding.decode_save(&dormant.kept);
        let mut kept = kept.map_err(|error| SaveError::Encoding(error.0))?;
        let is_of_a_level = kept.sheet.drawn.entities.is_empty() && kept.imprints.is_empty();
        if id == keeper_of(world.zone_of(entity)) {
            // One of the level whose bearer is elsewhere since hangs where its level has it.
            let is_gone = |parent| world.entity_with_id(parent).is_none() && is_awake(parent);
            let gone = kept.sheet.parents().filter(|(_, parent)| is_gone(*parent));
            let left: Vec<_> = gone.map(|(one, _)| one).collect();
            left.iter()
                .for_each(|one| forget_the_parent(&mut kept.sheet, *one));
            keepers.insert(id);
        } else if is_of_a_level && made.contains(&id) {
            // Its level is another's here: what was kept of it says nothing.
            retain(&mut said.sheet, |_, name| name == PARENT);
            put_back(save, said);
            continue;
        }
        let parent = world.get::<Parent>(entity).map(|parent| parent.0);
        sleepers.push(Sleeper {
            id,
            parent: parent.and_then(|parent| world.persistent_id(parent)),
            is_in_place: dormant.place == world.zone_of(entity),
            is_of_a_level,
            said,
            kept,
        });
    }

    let outlines = sleepers.iter().flat_map(|one| &one.kept.outlines);
    let bearers = outlines.flat_map(|one| one.bearers.iter().map(|id| (*id, one.root)));
    let bearers: HashMap<PersistentId, PersistentId> = bearers.collect();
    // Who is not among the children of the world's as the save will have them.
    let mut apart = keepers.clone();
    for one in sleepers.iter_mut().filter(|one| !keepers.contains(&one.id)) {
        let id = one.id;
        let told = parent_told(one.kept_sheet(), id);
        // From a part of one asleep, it hung from its root meanwhile; from one of the level that
        // is not there, from no one, and it does still while it is in that place.
        let hangs_as_told = told.is_some_and(|told| {
            let stand_in = told.and_then(|parent| bearers.get(&parent).copied());
            one.parent == stand_in && (stand_in.is_some() || told.is_none() || one.is_in_place)
        });
        if hangs_as_told {
            apart.extend(told.flatten().map(|_| id));
        } else {
            one.hang_as_today();
        }
    }
    let kept = sleepers.iter_mut().map(|one| &mut one.kept);
    settle_orders(save, kept, &children_in(world, &apart), below);
    for one in sleepers {
        put_back(save, one.kept);
    }
    listed.retain(|id| !keepers.contains(id));
    save.sheet.drawn.entities = listed;
    Ok(keepers)
}

/// One asleep, as the save of its world is written.
struct Sleeper {
    id: PersistentId,
    /// Whom it hangs from in the world.
    parent: Option<PersistentId>,
    /// Whether it is in the place it fell asleep in.
    is_in_place: bool,
    /// Whether it is of the level of its place, and no imprint.
    is_of_a_level: bool,
    /// What the save says of it as it stands, bare.
    said: SaveRecord,
    /// What it kept.
    kept: SaveRecord,
}

impl Sleeper {
    /// Returns the sheet it kept that says whom it hangs from.
    fn kept_sheet(&mut self) -> &mut Sheet {
        own_sheet(&mut self.kept)
    }

    /// Has what it kept hang it where it hangs in the world.
    fn hang_as_today(&mut self) {
        let id = self.id;
        forget_the_parent(self.kept_sheet(), id);
        if self.is_of_a_level {
            let mut said = std::mem::take(&mut self.said);
            retain(&mut said.sheet, |_, name| name == PARENT);
            put_back(&mut self.kept, said);
            return;
        }
        let Some(parent) = self.parent.and_then(parent_to) else {
            return;
        };
        let into = match self.kept.imprints.first_mut() {
            Some(imprint) => &mut imprint.sheet.added,
            None => &mut self.kept.sheet.drawn,
        };
        give(into, id, vec![(PARENT.to_owned(), parent)]);
    }
}

/// Returns the children of each entity of `world` in order, but those of `apart`.
fn children_in(world: &World, apart: &HashSet<PersistentId>) -> Children {
    let entities = world_in_tree_order(world).into_iter();
    let entities = entities.filter_map(|one| Some((world.persistent_id(one)?, one)));
    let entities = entities.filter(|(id, _)| !apart.contains(id));
    let mut children = Children::new();
    for (id, entity) in entities {
        let parent = world.get::<Parent>(entity).map(|parent| parent.0);
        let parent = parent.and_then(|parent| world.persistent_id(parent));
        children.entry(parent).or_default().push(id);
    }
    children
}
