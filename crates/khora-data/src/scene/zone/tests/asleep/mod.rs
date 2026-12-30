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

//! What names an entity of a zone left, and what a zone left names: each finds the other
//! again, under the id it had.

mod between;
mod bound_as_now;
mod going_back;
mod guards;
mod identities;
mod keys;
mod players;
mod random_journeys;
mod sweeps;
mod unreadable;

use super::*;
use crate::scene::record::ReportKind;

/// A level of doors, 1 to `count`, each standing at its number and locked to no key.
fn doors(count: u64) -> SceneRecord {
    level(|world| {
        for n in 1..=count {
            let door = put(world, n, &format!("Door {n}"), n as f32);
            world.add_component(door, ZoneLock::default()).expect("new");
        }
    })
}

impl Trip {
    /// Makes an entity called `name`, naming no one, in the active zone.
    fn make(&mut self, name: &str) -> EntityId {
        self.world
            .spawn((Transform::identity(), Name::new(name), ZoneLock::default()))
    }

    /// Makes `entity` name `whom`.
    #[track_caller]
    fn point(&mut self, entity: EntityId, whom: EntityId) {
        let lock = ZoneLock { key: Some(whom) };
        assert!(self.world.set_component(entity, lock), "it has a lock");
    }

    /// Returns whom `entity` names, whatever became of them.
    #[track_caller]
    fn named_by(&self, entity: EntityId) -> Option<EntityId> {
        self.world
            .get::<ZoneLock>(entity)
            .expect("it has a lock")
            .key
    }

    /// Moves `entity` to `x`.
    #[track_caller]
    fn walk(&mut self, entity: EntityId, x: f32) {
        let there = Transform::from_translation(Vec3::new(x, 0.0, 0.0));
        assert!(self.world.set_component(entity, there));
    }

    /// Fails unless `entity` is neither alive nor asleep.
    #[track_caller]
    fn assert_dead(&self, entity: EntityId, context: &str) {
        assert!(!self.world.contains(entity), "{context}: it is alive");
        assert!(!self.world.is_asleep(entity), "{context}: it is asleep");
    }

    /// Fails unless whom `entity` names is no one: dead, or nobody at all.
    #[track_caller]
    fn assert_names_no_one(&self, entity: EntityId, context: &str) {
        if let Some(whom) = self.named_by(entity) {
            self.assert_dead(whom, context);
        }
    }

    /// Spawns `many` entities, and fails if one is given an id or an index of `kept`.
    #[track_caller]
    fn assert_given_to_no_one(&mut self, kept: &[EntityId], many: usize, context: &str) {
        for _ in 0..many {
            let made = self.world.spawn(());
            let taken = kept.iter().find(|one| one.index == made.index);
            assert_eq!(taken, None, "{context}: given to {made:?}");
        }
    }
}

/// Fails unless `said` tells that the lock of `holder` names no one, and nothing else.
#[track_caller]
fn assert_says_dead(said: &[ReportEntry], holder: PersistentId) {
    let [entry] = said else {
        panic!("one thing is said, not {said:?}");
    };
    assert_eq!(entry.entity, Some(holder), "{entry:?}");
    assert_eq!(entry.component.as_deref(), Some("ZoneLock"), "{entry:?}");
    assert_eq!(entry.kind, ReportKind::DeadReference);
}

/// Returns what the entity `n` of a level is known by in `zone`.
fn known_in(zone: ZoneId, n: u64) -> PersistentId {
    PersistentId::within(zone.as_id(), id(n))
}
