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

//! Imprints that follow their stamp while an entity their parts name is away with its zone.

use khora_macros::Component;

use super::*;
use crate::scene::{apply, Identity};
use crate::tests::zone::zone;

/// A latch: the entity that opens it, and how many bolts it has.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct Latch {
    opener: Option<EntityId>,
    bolts: u32,
}

/// Returns a crate whose lid has a latch of one bolt.
fn latched() -> SceneRecord {
    edited(&a_crate(), |world| {
        let lid = at(world, 2);
        let latch = Latch {
            opener: None,
            bolts: 1,
        };
        world.add_component(lid, latch).expect("it has none");
    })
}

/// **A part keeps whom it names through a follow**, alive or asleep: the stamp's author changed
/// another field of the same component.
#[test]
fn a_part_that_follows_keeps_naming_one_asleep() {
    for away in [false, true] {
        let mut running = Running::new();
        let stamp = running.stamp(latched());
        let root = running.lay(stamp);
        let lid = running.part(root, 2);
        running.world.set_active_zone(Some(zone(1)));
        let door = running.world.spawn(Name::new("Door"));
        running.world.set_active_zone(None);
        running.world.persistent_id(door).expect("it lives");
        let named = Latch {
            opener: Some(door),
            bolts: 1,
        };
        assert!(running.world.set_component(lid, named));
        let out = away.then(|| running.world.take_zone_out(zone(1)));
        assert_eq!(running.world.is_asleep(door), away);

        let mut author = World::new();
        apply(&mut author, &latched(), Identity::Keep).expect("the stamp opens");
        let part = at(&author, 2);
        author.get_mut::<Latch>(part).expect("latched").bolts = 5;
        running.edit(stamp, capture_world(&author).expect("the stamp captures"));
        let outcome = running.follow();

        assert_eq!(outcome.refused, []);
        if let Some(out) = out {
            running.world.put_zone_in(out).expect("it goes back");
        }
        let latch = running.world.get::<Latch>(lid).copied();
        assert_eq!(latch, Some(Latch { bolts: 5, ..named }), "away: {away}");
    }
}
