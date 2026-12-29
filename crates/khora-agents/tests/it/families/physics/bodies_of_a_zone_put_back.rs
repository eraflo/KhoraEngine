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

//! A zone left takes its bodies out of the provider, and put back whole it brings each one
//! where it was.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::math::Vec3;
use khora_data::ecs::{BodyMotion, Collider, GlobalTransform, Transform};

use super::rig::{Rig, HALF};

/// Returns where `entity` is drawn.
fn drawn_at(rig: &Rig, entity: EntityId) -> Vec3 {
    let drawn = rig.world.get::<GlobalTransform>(entity).expect("drawn");
    drawn.0.translation()
}

/// How many bodies and colliders the provider holds.
fn held_by_the_provider(rig: &Rig) -> (usize, usize) {
    let provider = rig.provider.lock().expect("provider mutex");
    let bodies = provider.get_all_bodies().len();
    (bodies, provider.get_all_colliders().len())
}

/// **A zone put back whole has its bodies again**: one at rest is where it lay, one in the
/// air falls on from where it was, and a wall with no body stands.
#[test]
fn a_zone_put_back_has_its_bodies_where_they_were() {
    let mut rig = Rig::new();
    rig.spawn_ground();
    let zone = ZoneId::named("wood");
    rig.world.set_active_zone(Some(zone));
    let resting = rig.spawn_crate(Vec3::new(20.0, HALF, 0.0));
    let flying = rig.spawn_crate(Vec3::new(5.0, 40.0, 0.0));
    let wall = Transform::from_translation(Vec3::new(-4.0, 1.0, 0.0));
    rig.spawn_standalone(wall, Collider::new_box(Vec3::new(HALF, HALF, HALF)));
    rig.frames(60);
    let there = held_by_the_provider(&rig);
    let [rested, flew] = [resting, flying].map(|one| drawn_at(&rig, one));
    let speed = rig
        .world
        .get::<BodyMotion>(flying)
        .expect("it moves")
        .linear;
    assert!(speed.y < -5.0, "premise: it falls: {speed:?}");

    let left = rig.world.take_zone_out(zone);
    rig.frames(2);
    assert_eq!(held_by_the_provider(&rig), (1, 1), "the ground alone");
    assert!(rig.world.put_zone_in(left).is_ok());
    rig.frames(2);

    let strayed = (drawn_at(&rig, resting) - rested).length();
    assert!(strayed < 1e-2, "the crate at rest strayed by {strayed} m");
    let fell = (drawn_at(&rig, flying) - flew).length();
    assert!(fell < 1.0, "the one in the air strayed by {fell} m");
    let now = rig
        .world
        .get::<BodyMotion>(flying)
        .expect("it moves")
        .linear;
    assert!(
        (now - speed).length() < 1.0,
        "it fell at {speed:?}, not {now:?}"
    );
    assert_eq!(held_by_the_provider(&rig), there);
}
