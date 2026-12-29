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

//! What the entities of a load are known by once it lands beside entities known by the same.

use std::collections::BTreeSet;

use khora_core::script::ScriptValue;
use khora_data::ecs::{Name, Parent, SemanticDomain, Transform};
use khora_data::scene::{prepare, prepare_with, Prepared};

use super::declared_components::{attach, declare, entity_field, health_fields, with_fields};
use super::*;

/// Four entities, their identities in order: two authored, then two created.
///
/// Each names the next one; the second is under the first, the fourth under the third.
fn ring() -> (SceneRecord, [PersistentId; 4]) {
    let mut world = World::new();
    declare(
        &mut world,
        "Health",
        SemanticDomain::Physics,
        health_fields(),
    );
    let made: Vec<EntityId> = (0..4)
        .map(|n| world.spawn((Transform::identity(), Name::new(format!("number {n}")))))
        .collect();
    for (n, entity) in made.iter().enumerate() {
        let next = ScriptValue::Entity(made[(n + 1) % 4]);
        attach(
            &mut world,
            *entity,
            "Health",
            with_fields(&[("target", next)]),
        );
    }
    assert!(world.set_parent(made[1], Some(made[0])));
    assert!(world.set_parent(made[3], Some(made[2])));
    for authored in &made[..2] {
        world.mark_authored(*authored).expect("alive");
    }
    let ids = [0, 1, 2, 3].map(|n| world.persistent_id(made[n]).expect("alive"));
    assert_eq!(
        ids.map(PersistentId::is_created),
        [false, false, true, true]
    );
    (capture_world(&world).expect("captures"), ids)
}

/// A world where the first and the third identity of [`ring`] name entities already.
fn taken(ids: &[PersistentId; 4]) -> (World, [EntityId; 2]) {
    let mut world = World::new();
    let holders = [ids[0], ids[2]].map(|id| {
        let holder = world.spawn(Name::new("there first"));
        world.set_persistent_id(holder, id);
        holder
    });
    (world, holders)
}

/// How a record is prepared for a world.
type Preparer = fn(&mut World, &SceneRecord) -> Prepared;

/// The two ways a load is prepared.
pub(super) fn both_ways() -> [(&'static str, Preparer); 2] {
    [
        ("off the frame", |world, record| {
            let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
            prepare_with(&catalog, hold, record.clone()).expect("prepares")
        }),
        ("on the frame", |world, record| {
            prepare(world, record.clone()).expect("prepares")
        }),
    ]
}

/// Returns the entity `applied` made of each of `ids`, in order.
fn landed(applied: &Applied, ids: &[PersistentId; 4]) -> [EntityId; 4] {
    let of: HashMap<PersistentId, EntityId> = applied.entities.iter().copied().collect();
    ids.map(|id| of[&id])
}

/// Fails unless each of `made` names the next one and hangs where it did.
#[track_caller]
fn assert_a_ring(world: &World, made: &[EntityId; 4], case: &str) {
    for n in 0..4 {
        let name = world.get::<Name>(made[n]).map(|name| name.0.clone());
        assert_eq!(name, Some(format!("number {n}")), "{case}");
        let target = entity_field(world, made[n], "Health", "target");
        assert_eq!(target, made[(n + 1) % 4], "{case}: whom {n} names");
        let above = world.get::<Parent>(made[n]).map(|parent| parent.0);
        let expected = (n % 2 == 1).then(|| made[n - 1]);
        assert_eq!(above, expected, "{case}: what {n} is under");
        let below = world.get::<Children>(made[n]).map(|list| list.0.clone());
        let expected = (n % 2 == 0).then(|| vec![made[n + 1]]);
        assert_eq!(below, expected, "{case}: what is under {n}");
    }
}

/// Fails unless each entity of `world` is known by an identity of its own.
#[track_caller]
fn assert_all_told_apart(world: &World, case: &str) {
    let ids: BTreeSet<PersistentId> = world
        .iter_entities()
        .map(|entity| {
            let id = world.persistent_id(entity).expect("alive");
            assert_eq!(world.entity_with_id(id), Some(entity), "{case}: {id:?}");
            id
        })
        .collect();
    assert_eq!(ids.len(), world.entity_count(), "{case}");
}

#[test]
fn an_identity_taken_gets_a_fresh_one_and_the_rest_keep_theirs() {
    let (record, ids) = ring();
    for (case, prepared) in both_ways() {
        let (mut world, holders) = taken(&ids);
        let load = prepared(&mut world, &record);
        let applied = load.commit(&mut world, Identity::Keep);

        let made = landed(&applied, &ids);
        let known = made.map(|entity| world.persistent_id(entity).expect("alive"));
        assert_eq!([known[1], known[3]], [ids[1], ids[3]], "{case}: the free");
        assert!(!ids.contains(&known[0]), "{case}: the authored one taken");
        assert!(!known[0].is_created(), "{case}: authored still");
        assert!(!ids.contains(&known[2]), "{case}: the created one taken");
        assert!(known[2].is_created(), "{case}: created still");
        let there = [ids[0], ids[2]].map(|id| world.entity_with_id(id));
        assert_eq!(there, holders.map(Some), "{case}: those there first");
        assert_eq!(world.entity_count(), 6, "{case}");
        assert_all_told_apart(&world, case);
        assert_a_ring(&world, &made, case);
    }
}

/// An identity taken between the reading and the landing is taken too.
#[test]
fn an_identity_taken_since_a_load_was_read_gets_a_fresh_one() {
    let (record, ids) = ring();
    for (case, prepared) in both_ways() {
        let mut world = World::new();
        let load = prepared(&mut world, &record);
        let freed = world.spawn(Name::new("gone since"));
        world.set_persistent_id(freed, ids[0]);
        let holder = world.spawn(Name::new("there first"));
        world.set_persistent_id(holder, ids[1]);
        assert!(world.despawn(freed));

        let applied = load.commit(&mut world, Identity::Keep);

        let made = landed(&applied, &ids);
        let known = made.map(|entity| world.persistent_id(entity).expect("alive"));
        assert_eq!([known[0], known[2], known[3]], [ids[0], ids[2], ids[3]]);
        assert!(!ids.contains(&known[1]), "{case}");
        assert_eq!(world.entity_with_id(ids[1]), Some(holder), "{case}");
        assert_all_told_apart(&world, case);
        assert_a_ring(&world, &made, case);
    }
}

#[test]
fn every_entity_of_a_fresh_load_is_a_new_authored_one() {
    let (record, ids) = ring();
    for (case, prepared) in both_ways() {
        let (mut world, holders) = taken(&ids);
        for copies in 1..=2 {
            let load = prepared(&mut world, &record);
            let applied = load.commit(&mut world, Identity::Fresh);

            let made = landed(&applied, &ids);
            for entity in made {
                let id = world.persistent_id(entity).expect("alive");
                assert!(!id.is_created(), "{case}: {id:?} is authored");
                assert!(!ids.contains(&id), "{case}: {id:?} is the file's");
            }
            let there = [ids[0], ids[2]].map(|id| world.entity_with_id(id));
            assert_eq!(there, holders.map(Some), "{case}: those there first");
            assert_eq!(world.entity_count(), 2 + 4 * copies, "{case}");
            assert_all_told_apart(&world, case);
            assert_a_ring(&world, &made, case);
        }
    }
}
