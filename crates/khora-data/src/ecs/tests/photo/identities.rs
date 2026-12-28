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

//! Every entity a photo holds has its persistent identity, the one its world knows it by.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::ecs::WorldPhoto;
use crate::tests::rng::Rng;

/// Asked by identity alone, a photo creates none: what it finds, it was given.
#[test]
fn every_live_entity_of_a_photo_has_its_identity() {
    let (mut world, cast) = crowd();
    let bare = world.spawn(());
    let authored = world.mark_authored(cast.entities[2]).expect("alive");
    assert!(world.despawn(cast.entities[3]));
    let gone = cast.entities[3];

    let photo = world.photo();

    let live: Vec<EntityId> = world.iter_entities().collect();
    assert_eq!(live.len(), 8, "seven of the crowd and the bare one");
    let mut ids = HashSet::new();
    for &entity in &live {
        let id = world.persistent_id(entity).expect("alive");
        assert_eq!(
            photo.entity_with_id(id),
            Some(entity),
            "{entity:?} by {id:?}"
        );
        assert_eq!(photo.persistent_id(entity), Some(id));
        assert!(ids.insert(id), "{id:?} names two entities");
    }
    assert!(live.contains(&bare));
    assert_eq!(photo.entity_with_id(authored), Some(cast.entities[2]));
    assert_eq!(photo.persistent_id(gone), None);
}

#[test]
fn a_photo_keeps_the_identities_its_world_gives_and_forgets_after_it() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    let [first, second] = [cast.entities[0], cast.entities[1]];
    let known = [first, second].map(|entity| world.persistent_id(entity).expect("alive"));

    let renamed = PersistentId::authored(99);
    world.set_persistent_id(first, renamed);
    assert!(world.despawn(second));
    let made = world.spawn(Position(9));
    let new = world.persistent_id(made).expect("alive");

    assert_eq!(photo.persistent_id(first), Some(known[0]));
    assert_eq!(photo.entity_with_id(renamed), None);
    assert_eq!(photo.entity_with_id(known[1]), Some(second));
    assert_eq!(photo.entity_with_id(new), None);
    assert_eq!(world.entity_with_id(known[1]), None);
    assert!(photo.contains(second) && !photo.contains(made));
}

/// The identities given for a photo are the ones the world goes on from.
#[test]
fn an_entity_made_after_a_photo_takes_an_identity_of_its_own() {
    let (mut world, _) = crowd();
    let photo = world.photo();
    let before: HashSet<PersistentId> = (world.iter_entities())
        .map(|entity| world.persistent_id(entity).expect("alive"))
        .collect();
    for n in 0..20 {
        let made = world.spawn(Position(n));
        let id = world.persistent_id(made).expect("alive");
        assert!(!before.contains(&id), "{id:?} is another's");
        assert_eq!(photo.entity_with_id(id), None);
    }
}

/// Who holds which identity, kept as two maps.
#[derive(Clone, Default)]
struct TwoMaps {
    by_entity: HashMap<EntityId, PersistentId>,
    by_id: HashMap<PersistentId, EntityId>,
}

impl TwoMaps {
    fn give(&mut self, entity: EntityId, id: PersistentId) {
        self.forget(entity);
        if let Some(former) = self.by_id.insert(id, entity) {
            self.by_entity.remove(&former);
        }
        self.by_entity.insert(entity, id);
    }

    fn forget(&mut self, entity: EntityId) {
        if let Some(id) = self.by_entity.remove(&entity) {
            self.by_id.remove(&id);
        }
    }

    /// Fails unless `world` finds by each of `ids` the entity these maps say, or none.
    #[track_caller]
    fn assert_found(&self, world: &World, ids: &HashSet<PersistentId>, context: &str) {
        for id in ids {
            let holder = self.by_id.get(id).copied();
            assert_eq!(world.entity_with_id(*id), holder, "{context}: by {id:?}");
        }
    }
}

/// Identities given, moved and forgotten at random, over few indices used again and again:
/// the world and each photo of it answer as two plain maps do, stale entities included.
#[test]
fn identities_moved_at_random_under_photos_are_those_of_two_maps() {
    for seed in 1..=60 {
        let mut rng = Rng::new(seed);
        let mut world = World::with_identity_seed(seed);
        let mut model = TwoMaps::default();
        let mut ever: Vec<EntityId> = (0..4).map(|_| world.spawn(())).collect();
        let mut ids = HashSet::new();
        let mut photos: Vec<(WorldPhoto, TwoMaps)> = Vec::new();

        for turn in 0..300 {
            let context = format!("play {seed}, turn {turn}");
            // Any entity there ever was: most are gone, their index another's.
            let entity = ever[ever.len() - 1 - rng.below(ever.len().min(12))];
            let live = world.contains(entity);
            match rng.below(9) {
                0 | 1 => ever.push(world.spawn(())),
                2 => {
                    assert_eq!(world.despawn(entity), live, "{context}");
                    model.forget(entity);
                }
                3 | 4 => {
                    // Few numbers, so one is often another's already; some are created ones.
                    let number = rng.below(10) as u64;
                    let id = match rng.below(2) {
                        0 => PersistentId::authored(number),
                        _ => PersistentId::seeded(seed, number),
                    };
                    world.set_persistent_id(entity, id);
                    ids.insert(id);
                    if live {
                        model.give(entity, id);
                    }
                }
                5 => {
                    let held = model.by_entity.get(&entity).copied();
                    let marked = world.mark_authored(entity);
                    assert_eq!(marked.is_some(), live, "{context}");
                    if let Some(id) = marked {
                        let kept = held.filter(|id| !id.is_created());
                        assert_eq!(id, kept.unwrap_or(id), "{context}: re-tagged");
                        assert!(!id.is_created(), "{context}");
                        ids.insert(id);
                        model.give(entity, id);
                    }
                }
                6 | 7 => {
                    let asked = world.persistent_id(entity);
                    assert_eq!(asked.is_some(), live, "{context}: {entity:?}");
                    if let Some(id) = asked {
                        let held = model.by_entity.get(&entity).copied();
                        assert_eq!(id, held.unwrap_or(id), "{context}: {entity:?}");
                        assert!(held.is_some() || !model.by_id.contains_key(&id));
                        ids.insert(id);
                        model.give(entity, id);
                    }
                }
                _ => {
                    let photo = world.photo();
                    // The photo gave one to whoever had none: held by no one else.
                    for entity in world.iter_entities() {
                        let id = world.persistent_id(entity).expect("alive");
                        let held = model.by_entity.get(&entity).copied();
                        assert_eq!(id, held.unwrap_or(id), "{context}: {entity:?}");
                        assert!(held.is_some() || !model.by_id.contains_key(&id));
                        ids.insert(id);
                        model.give(entity, id);
                    }
                    photos.push((photo, model.clone()));
                    if photos.len() > 3 {
                        photos.remove(rng.below(3));
                    }
                }
            }
            model.assert_found(&world, &ids, &context);
            for (photo, then) in &photos {
                then.assert_found(photo, &ids, &format!("{context}, a photo"));
                let known = then.by_entity.get(&entity).copied();
                assert_eq!(photo.persistent_id(entity), known, "{context}, a photo");
            }
        }
    }
}
