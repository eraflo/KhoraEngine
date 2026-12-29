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

//! A component whose `Clone` panics as a load lands leaves the world without the load.

use super::*;
use crate::ecs::tests::photo::panicking_copies::breaks;

/// Breaks a landing at each copy it makes in turn, on a page of the game's or on the one zones
/// share: nothing of it is there, all goes on, and the same level lands when asked again.
#[track_caller]
fn assert_all_or_nothing_lands(into: Option<ZoneId>, photographed: bool) {
    let level = family_of(5);
    for spared in 0.. {
        let context =
            format!("into {into:?}, photographed: {photographed}, broken after {spared} copies");
        assert_eq!(values_alive(), 0, "{context}: at first");
        let mut world = World::new();
        stock(&mut world, 1, 4);
        world.set_active_zone(Some(zone(2)));
        stock(&mut world, 5, 4);
        world.set_active_zone(None);
        let before = holdings(&world);
        let load = prepared(&world, &level, into);
        let photo = photographed.then(|| world.photo());

        let broken = breaks(spared, || {
            land(&mut world, load);
        });

        assert_eq!(world.active_zone(), None, "{context}");
        if let Some(photo) = photo {
            assert_eq!(holdings(&photo), before, "{context}: the photo");
        }
        if broken {
            assert_eq!(holdings(&world), before, "{context}");
            assert_eq!(world.zones().count(), 1, "{context}");
            for id in &level.entities {
                assert_eq!(world.entity_with_id(*id), None, "{context}");
            }
            maintain(&mut world, 4);
            assert_eq!(holdings(&world), before, "{context}: maintained");
            assert_eq!(values_alive(), 16, "{context}: a value is lost or left");
            let load = prepared(&world, &level, into);
            land(&mut world, load);
        }

        let after = holdings(&world);
        assert_eq!(after.len(), before.len() + 5, "{context}: landed");
        assert_all_kept(&before, &after, &context);
        stock(&mut world, 60, 2);
        maintain(&mut world, 4);
        assert_eq!(holdings(&world).len(), after.len() + 2, "{context}");
        assert_eq!(values_alive(), 30, "{context}: a value is lost or left");
        assert_every_index_serves(&mut world, &context);
        drop(world);
        assert_eq!(values_alive(), 0, "{context}: in the end");
        if !broken {
            break;
        }
    }
}

#[test]
fn a_clone_that_panics_as_a_load_joins_leaves_the_world_as_it_was() {
    for into in [None, Some(zone(1))] {
        assert_all_or_nothing_lands(into, false);
    }
}

/// The columns it joins are the photo's too, and are copied first.
#[test]
fn a_clone_that_panics_as_a_load_joins_a_photographed_page_leaves_the_world_as_it_was() {
    for into in [None, Some(zone(1))] {
        assert_all_or_nothing_lands(into, true);
    }
}
