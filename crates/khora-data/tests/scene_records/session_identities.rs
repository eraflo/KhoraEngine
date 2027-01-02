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

//! Created identities across sessions: each session numbers its entities in a
//! way of its own, unless it is replayed from the same seed.

use std::collections::HashSet;

use khora_core::asset::AssetUUID;
use khora_data::ecs::{Name, Transform};
use khora_data::scene::{capture_save, compose, prepare_game, NoStamps};

use super::*;

/// Returns the game `playing`, started from `level`, saved and loaded into `session`.
fn save_and_load(playing: &World, level: &SceneRecord, mut session: World) -> World {
    let save = capture_save(playing, AssetUUID::new(), level, &NoStamps)
        .unwrap_or_else(|error| panic!("the game does not save: {error}"));
    compose(level, &save, &NoStamps)
        .and_then(|record| prepare_game(&mut session, &record))
        .unwrap_or_else(|error| panic!("the game does not load: {error}"))
        .commit(&mut session, Identity::Keep);
    session
}

/// Spawns `count` entities as a game does, and returns the identity of each.
fn spawn_and_ask(world: &mut World, count: usize) -> Vec<PersistentId> {
    (0..count)
        .map(|_| {
            let entity = world.spawn(Transform::identity());
            let id = world.persistent_id(entity).expect("a live entity");
            assert!(id.is_created(), "{id:?} reads as authored");
            id
        })
        .collect()
}

/// An entity made in one session is never taken for one made in another: two
/// worlds share no identity, unless both draw from one seed, and then all.
#[test]
fn two_sessions_never_number_an_entity_alike() {
    let first: HashSet<PersistentId> = spawn_and_ask(&mut World::new(), 256).into_iter().collect();
    let second: HashSet<PersistentId> = spawn_and_ask(&mut World::new(), 256).into_iter().collect();
    assert_eq!(first.len(), 256, "one session numbers two entities alike");
    let shared = first.intersection(&second).count();
    assert_eq!(shared, 0, "{shared} identities of 256 are in both sessions");

    let replayed = |seed| spawn_and_ask(&mut World::with_identity_seed(seed), 64);
    assert_eq!(replayed(7), replayed(7), "one seed, one numbering");
    assert_ne!(replayed(7), replayed(8), "two seeds, two numberings");
}

/// What a game makes after a save, then forgets by loading it, leaves its
/// identity to no one: what it makes after the load is known by another.
#[test]
fn an_entity_made_after_a_load_takes_no_identity_of_the_former_session() {
    let mut playing = World::new();
    let door = playing.spawn((Transform::identity(), Name::new("Door")));
    playing.mark_authored(door).expect("authored");
    let level = capture_world(&playing).expect("captures");
    let kept = spawn_and_ask(&mut playing, 1)[0];

    let mut loaded = save_and_load(&playing, &level, World::new());
    let forgotten = spawn_and_ask(&mut playing, 8);
    let made = spawn_and_ask(&mut loaded, 8);

    assert!(
        loaded.entity_with_id(kept).is_some(),
        "the saved entity keeps the identity it was given"
    );
    assert!(
        made.iter().all(|id| !forgotten.contains(id)),
        "{made:?} were made after the load, {forgotten:?} by the session before it"
    );
}

/// A replay from the seed of the session it was saved in still gives no
/// entity an identity the save holds.
#[test]
fn a_session_replayed_from_one_seed_skips_the_identities_a_load_brought() {
    const SEED: u64 = 42;
    let mut playing = World::with_identity_seed(SEED);
    let door = playing.spawn((Transform::identity(), Name::new("Door")));
    playing.mark_authored(door).expect("authored");
    let level = capture_world(&playing).expect("captures");
    let saved = spawn_and_ask(&mut playing, 8);

    let mut loaded = save_and_load(&playing, &level, World::with_identity_seed(SEED));
    let made = spawn_and_ask(&mut loaded, 8);

    let known: HashSet<PersistentId> = saved.iter().chain(&made).copied().collect();
    assert_eq!(known.len(), 16, "{made:?} repeat identities of {saved:?}");
    for id in &saved {
        assert!(
            loaded.entity_with_id(*id).is_some(),
            "{id:?} was taken from the entity it was saved for"
        );
    }
}
