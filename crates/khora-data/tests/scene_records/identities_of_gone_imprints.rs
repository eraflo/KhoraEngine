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

//! An imprint made in play and then gone leaves its identity to no one.

use khora_core::asset::AssetUUID;
use khora_data::ecs::Name;
use khora_data::scene::lay_stamp_at;

use super::stamp_sample::{id, turret, Library};
use super::*;

/// An arrow despawned is never taken for the next one: what still names the
/// first by its identity finds nothing.
#[test]
fn an_imprint_made_in_play_takes_no_identity_of_one_that_is_gone() {
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret().record);
    let mut world = World::new();

    let mut given = Vec::new();
    for _ in 0..3 {
        let root = world.reserver().reserve();
        lay_stamp_at(&mut world, root, stamp, &library).expect("the stamp is laid");
        given.push(id(&world, root));
        world.despawn_subtree(root);
    }
    let spawned = world.spawn(Name::new("Arrow"));
    given.push(id(&world, spawned));

    let mut once = given.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), given.len(), "given more than once: {given:?}");
}
