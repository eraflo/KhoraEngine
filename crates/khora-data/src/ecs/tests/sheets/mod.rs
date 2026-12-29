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
//! Sheets laid on a world: it goes back to the moment one was laid, or keeps what came since.

mod change_detection;
mod edited_scripts;
pub(super) mod entity_ids;
mod gestures;
mod moved_values;
mod pressed;
pub(super) mod random_play;
mod stacked;

use std::collections::{BTreeMap, HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::script::ScriptValue;

use super::photo::random_play::{play, play_among};
use super::photo::{
    compact, components_of, crowd, empty_world, note_fields, relaid_note, Cast, Held, Rows, Upkeep,
};
use super::runtime_components::{declare, field, layout, read, slot, write};
use super::{NonCopyableComponent, Position, RenderId, RenderTag, SoaSpeed, Velocity};
use crate::ecs::{
    Children, Component, ComponentKey, FieldKind, Parent, SemanticDomain, SheetId, WipedSheet,
    World, WorldPhoto,
};
use crate::tests::rng::Rng;

/// Returns the sheet laid last on `world`, with its photo.
#[track_caller]
pub(super) fn last_laid(world: &World) -> (SheetId, &WorldPhoto) {
    world.laid_sheets().next_back().expect("a sheet is laid")
}

/// Wipes the sheet laid last on `world`, and fails unless it is `sheet` and stays laid.
#[track_caller]
pub(super) fn wipe(world: &mut World, sheet: SheetId) -> WipedSheet {
    let wiped = world.wipe_sheet().expect("a sheet is laid");
    assert_eq!(wiped.sheet, sheet, "the sheet laid last is wiped");
    assert_eq!(last_laid(world).0, sheet, "a wiped sheet stays laid");
    wiped
}

/// The pages of `held` that have rows, in order.
///
/// A page made on a sheet stays behind, empty.
fn filled(held: &Held) -> Vec<&Rows> {
    let filled = held.pages.iter().filter(|(_, _, rows)| !rows.is_empty());
    filled.collect()
}

/// Fails unless `world` is what `then` read of it: entities, ids, identities, values, and
/// the order of the rows. What is declared is not compared.
#[track_caller]
fn assert_put_back(world: &World, then: &Held, context: &str) {
    let held = Held::of(world);
    assert_eq!(held.entities, then.entities, "{context}: the entities");
    assert_eq!(held.count, then.count, "{context}: how many");
    assert_eq!(held.components, then.components, "{context}: the values");
    assert_eq!(filled(&held), filled(then), "{context}: the rows");
    assert_eq!(held.queried, then.queried, "{context}: a query");
    assert_eq!(held.tagged, then.tagged, "{context}: a marker's query");
}

/// Changes a [`crowd`] every way at once: writes, moves, removals, spawns and despawns.
///
/// Returns the entities it made.
fn stir(world: &mut World, cast: &Cast) -> Vec<EntityId> {
    let entity = |n: usize| cast.entities[n];
    world.end_run();
    world.get_mut::<Position>(entity(0)).expect("held").0 = 90;
    assert!(world.set_component(entity(3), SoaSpeed { x: 33.0 }));
    let text = ScriptValue::Str("stirred".to_owned());
    write(world, entity(1), cast.note, "text", text).expect("a text");
    world.remove_component::<Velocity>(entity(2)).expect("held");
    world
        .remove_component::<RenderTag>(entity(1))
        .expect("held");
    world.add_component(entity(0), RenderTag).expect("new");
    assert!(world.set_parent(entity(2), Some(entity(5))));
    assert!(world.despawn(entity(4)));
    let made = vec![
        world.spawn((Position(20), Velocity(20), RenderId(20))),
        world.spawn((Position(21), NonCopyableComponent("made".to_owned()))),
    ];
    assert!(world.despawn(entity(7)));
    compact(world);
    world.end_run();
    made
}

/// A world and its twin changed alike, each entity of one paired with its own in the other.
struct Alike {
    world: World,
    twin: World,
    /// Every live entity, by its id in each.
    pairs: Vec<(EntityId, EntityId)>,
    /// Those there from the start, known by one identity in both.
    first: HashSet<EntityId>,
}

impl Alike {
    /// Pairs two worlds that hold the same entities under the same ids.
    #[track_caller]
    fn new(world: World, twin: World) -> Self {
        let pairs: Vec<_> = world.iter_entities().map(|id| (id, id)).collect();
        assert!(twin.iter_entities().eq(world.iter_entities()));
        let first = world.iter_entities().collect();
        Self {
            world,
            twin,
            pairs,
            first,
        }
    }

    /// Plays turn `n` on both, `ours` and `its` being two generators of one seed.
    #[track_caller]
    fn play(&mut self, cast: &Cast, ours: &mut Rng, its: &mut Rng, n: i32) {
        let (world, twin): (Vec<_>, Vec<_>) = self.pairs.iter().copied().unzip();
        play_among(&mut self.world, cast, &world, ours, n);
        play_among(&mut self.twin, cast, &twin, its, n);

        self.pairs.retain(|(entity, its)| {
            let alive = self.world.contains(*entity);
            assert_eq!(alive, self.twin.contains(*its), "turn {n}: {entity:?}");
            alive
        });
        let (world, twin): (HashSet<_>, HashSet<_>) = self.pairs.iter().copied().unzip();
        let made = self.world.iter_entities().filter(|id| !world.contains(id));
        let its = self.twin.iter_entities().filter(|id| !twin.contains(id));
        let (made, its): (Vec<_>, Vec<_>) = (made.collect(), its.collect());
        assert_eq!(made.len(), its.len(), "turn {n}: the entities made");
        assert!(made.len() < 2, "a turn makes one entity at most");
        self.pairs.extend(made.into_iter().zip(its));
    }

    /// Fails unless each entity holds in one world what it holds in the other.
    #[track_caller]
    fn assert_same_values(&self, context: &str) {
        assert_eq!(self.world.entity_count(), self.pairs.len(), "{context}");
        assert_eq!(self.twin.entity_count(), self.pairs.len(), "{context}");
        let to_twin: HashMap<_, _> = self.pairs.iter().copied().collect();
        let known: HashSet<_> = to_twin.values().copied().collect();
        // An id of an entity gone since names none of the other world's.
        let ours = |id: EntityId| to_twin.get(&id).copied();
        let its = |id: EntityId| known.contains(&id).then_some(id);
        for &(entity, twin) in &self.pairs {
            let context = format!("{context}: {entity:?}, {twin:?} in the twin");
            assert_eq!(
                unrelated(&self.world, entity),
                unrelated(&self.twin, twin),
                "{context}"
            );
            assert_eq!(
                relations(&self.world, entity, ours),
                relations(&self.twin, twin, its),
                "{context}: its place in the hierarchy"
            );
            if self.first.contains(&entity) {
                let ids = [&self.world, &self.twin].map(|world| world.persistent_id(entity));
                assert_eq!(ids[0], ids[1], "{context}: its identity");
            }
        }
    }
}

/// What `entity` holds that names no other entity.
fn unrelated(world: &World, entity: EntityId) -> BTreeMap<String, String> {
    let mut held = components_of(world, entity);
    held.remove(std::any::type_name::<Parent>());
    held.remove(std::any::type_name::<Children>());
    held
}

/// The parent and the children of `entity`, each as `named` knows it.
fn relations(
    world: &World,
    entity: EntityId,
    named: impl Fn(EntityId) -> Option<EntityId>,
) -> (Option<Option<EntityId>>, Option<Vec<Option<EntityId>>>) {
    let parent = world.get::<Parent>(entity).map(|parent| named(parent.0));
    let children = world.get::<Children>(entity);
    let children = children.map(|list| list.0.iter().copied().map(named).collect());
    (parent, children)
}

/// Fails if an index of `world` is lost to spawns: each one is alive or
/// is taken before the store grows. No id may be held back.
#[track_caller]
pub(super) fn assert_every_index_serves(world: &mut World, context: &str) {
    world.settle_reservations();
    let slots = world.entities.slots();
    // One slot is the entity that a reference to nothing names.
    let free = slots - world.entity_count() - 1;
    let made: HashSet<EntityId> = (0..free).map(|_| world.spawn(())).collect();
    assert_eq!(made.len(), free, "{context}: an id is given twice");
    let after = world.entities.slots();
    assert_eq!(after, slots, "{context}: an index is lost, of {free} free");
}
