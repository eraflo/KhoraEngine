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

//! A photo given back as a world: what it held, under the same ids, to be changed freely.

use khora_core::ecs::ZoneId;

use super::sharing::parted;
use super::*;

/// **The world given back holds what the photo does**, whatever the photographed one did
/// since, and shares its values until it writes one.
#[test]
fn a_photo_given_back_is_the_world_of_then() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    let then = Held::of(&photo);
    assert!(world.despawn(cast.entities[2]));
    assert!(world.set_component(cast.entities[1], Position(99)));

    let given = photo.to_world();

    assert_eq!(Held::of(&given), then);
    assert_eq!(parted(&given, &photo, &cast), []);
}

/// **What is done in a world given back stays in it**: neither the photo, nor the world
/// photographed, nor another given back sees it.
#[test]
fn a_world_given_back_is_its_own() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    let then = Held::of(&photo);
    let (mut given, other) = (photo.to_world(), photo.to_world());

    assert!(given.despawn(cast.entities[0]));
    assert!(given.set_component(cast.entities[1], Position(99)));
    let made = given.spawn(Position(7));

    assert!(then.entities.iter().all(|(one, _)| *one != made));
    assert_eq!(given.get::<Position>(made).map(|place| place.0), Some(7));
    let held = [&*photo, &world, &other].map(Held::of);
    assert!(held.iter().all(|held| *held == then));
}

/// **Zones and sleepers are given back too**: who is of each, the active one, and the ids
/// asleep, given to no one.
#[test]
fn a_photo_gives_the_zones_back() {
    let (mut world, cast) = crowd();
    let [wood, town] = ["wood", "town"].map(ZoneId::named);
    world.set_active_zone(Some(wood));
    let tree = world.spawn(Position(1));
    world.set_active_zone(Some(town));
    let gone = world.spawn(Position(2));
    drop(world.take_zone_out(town));
    world.set_active_zone(Some(wood));
    assert!(world.is_asleep(gone));

    let mut given = world.photo().to_world();

    assert_eq!(given.active_zone(), Some(wood));
    assert_eq!(given.zone_of(tree), Some(wood));
    assert_eq!(given.zone_of(cast.entities[0]), None);
    assert!(given.is_asleep(gone) && !given.contains(gone));
    let made: Vec<EntityId> = (0..50).map(|n| given.spawn(Position(n))).collect();
    assert!(made.iter().all(|one| one.index != gone.index));
    drop(given.take_zone_out(wood));
    assert!(given.is_asleep(tree));
    assert!(world.contains(tree), "the game goes on in its wood");
}
