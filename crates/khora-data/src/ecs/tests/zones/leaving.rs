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

//! Leaving with a zone told from dying, for the frame that follows.

use khora_core::ecs::ZoneId;

use crate::ecs::{EcsMaintenance, Transform, World};

#[test]
fn an_entity_that_left_with_its_zone_is_told_from_a_dead_one_for_a_frame() {
    let mut world = World::new();
    let zone = ZoneId::named("wood");
    world.set_active_zone(Some(zone));
    let [tree, dead] = [(); 2].map(|()| world.spawn(Transform::identity()));
    assert!(world.despawn(dead));
    let left = world.take_zone_out(zone);
    let mut maintenance = EcsMaintenance::new();

    // The frame it left in may be past its maintenance, or not.
    for _ in 0..2 {
        assert!(world.left_with_its_zone(tree));
        assert!(!world.left_with_its_zone(dead));
        maintenance.tick(&mut world);
    }
    assert!(!world.left_with_its_zone(tree), "kept for ever");
    world.forget_zone(left);
}

#[test]
fn an_entity_put_back_has_not_left() {
    let mut world = World::new();
    let zone = ZoneId::named("wood");
    world.set_active_zone(Some(zone));
    let tree = world.spawn(Transform::identity());

    let left = world.take_zone_out(zone);
    assert!(world.put_zone_in(left).is_ok());

    assert!(!world.left_with_its_zone(tree));
}
