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

//! The travellers: they leave with no zone, and stand where they stood once let off.

use khora_core::asset::AssetUUID;
use khora_core::math::{Mat4, Quaternion, Vec3};

use super::*;
use crate::ecs::{Children, Imprint, Member, Traveller};

/// The traveller called `name`.
fn traveller(name: &str) -> Traveller {
    Traveller {
        name: name.to_owned(),
    }
}

/// Spawns an entity called `name` in the active zone, standing at `place` under `parent`.
fn stand(world: &mut World, name: &str, place: Transform, parent: Option<EntityId>) -> EntityId {
    let entity = world.spawn((place, Name::new(name)));
    if parent.is_some() {
        assert!(world.set_parent(entity, parent));
    }
    entity
}

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_translation(Vec3::new(x, y, z))
}

/// Returns where `entity` stands in the world, by the places of all it hangs from.
fn standing(world: &World, entity: EntityId) -> Mat4 {
    let own = world.get::<Transform>(entity).expect("placed").to_mat4();
    match world.get::<Parent>(entity) {
        Some(parent) => standing(world, parent.0) * own,
        None => own,
    }
}

#[track_caller]
fn assert_stands(world: &World, entity: EntityId, there: Mat4) {
    let here = standing(world, entity);
    for (here, there) in here.cols.iter().zip(&there.cols) {
        let far = (here.x - there.x).abs()
            + (here.y - there.y).abs()
            + (here.z - there.z).abs()
            + (here.w - there.w).abs();
        assert!(far < 1e-3, "{entity:?} stands at {here:?}, not {there:?}");
    }
}

/// Returns the parent `entity` hangs from.
fn parent_of(world: &World, entity: EntityId) -> Option<EntityId> {
    world.get::<Parent>(entity).map(|parent| parent.0)
}

/// Returns what hangs from `entity`, in order.
fn children_of(world: &World, entity: EntityId) -> Vec<EntityId> {
    let children = world.get::<Children>(entity);
    children.map_or_else(Vec::new, |children| children.0.clone())
}

/// A harbour, zone 1: a boat turned, grown and out at sea, with a captain and a crate
/// aboard, and a bag on the captain.
struct Harbour {
    world: World,
    boat: EntityId,
    captain: EntityId,
    bag: EntityId,
    chest: EntityId,
}

impl Harbour {
    fn new() -> Self {
        let mut world = World::new();
        world.set_active_zone(Some(zone(1)));
        let turned = Quaternion::from_axis_angle(Vec3::Y, 0.7);
        let place = Transform::new(Vec3::new(10.0, 2.0, -4.0), turned, Vec3::ONE * 2.0);
        let boat = stand(&mut world, "Boat", place, None);
        let captain = stand(&mut world, "Captain", at(1.0, 0.5, 3.0), Some(boat));
        let bag = stand(&mut world, "Bag", at(0.0, 1.0, 0.2), Some(captain));
        let chest = stand(&mut world, "Crate", at(-1.0, 0.0, 0.0), Some(boat));
        let known = world.add_component(captain, traveller("captain"));
        known.expect("new");
        Self {
            world,
            boat,
            captain,
            bag,
            chest,
        }
    }
}

/// **A traveller let off stands where it stood**, with all beneath it: of the game, off the
/// boat, which stays in its zone with the rest of its load.
#[test]
fn a_traveller_let_off_stands_where_it_stood() {
    let Harbour {
        mut world,
        boat,
        captain,
        bag,
        chest,
    } = Harbour::new();
    let stood = [boat, captain, bag, chest].map(|one| (one, standing(&world, one)));

    assert_eq!(world.let_travellers_off(zone(1)), [captain]);

    for (entity, there) in stood {
        assert_stands(&world, entity, there);
    }
    assert_eq!(parent_of(&world, captain), None);
    assert_eq!(children_of(&world, boat), [chest]);
    assert_eq!(parent_of(&world, bag), Some(captain));
    assert_eq!([captain, bag].map(|one| world.zone_of(one)), [None; 2]);
    assert_eq!(
        [boat, chest].map(|one| world.zone_of(one)),
        [Some(zone(1)); 2]
    );
    assert_zones_agree(&world, "let off");
    assert!(
        world.let_travellers_off(zone(1)).is_empty(),
        "a second time"
    );
}

/// One that hangs from nothing only leaves the zone, whether or not it has a place.
#[test]
fn a_traveller_that_hangs_from_nothing_is_let_off_where_it_is() {
    let mut world = World::new();
    world.set_active_zone(Some(zone(1)));
    let placed = world.spawn((at(3.0, 0.0, 1.0), traveller("player")));
    let nowhere = world.spawn(traveller("memory"));
    let house = stand(&mut world, "House", at(1.0, 0.0, 0.0), None);

    let mut off = world.let_travellers_off(zone(1));
    off.sort_unstable_by_key(|entity| number(*entity));

    assert_eq!(off, [placed, nowhere]);
    assert_eq!(world.get::<Transform>(placed), Some(&at(3.0, 0.0, 1.0)));
    assert!(world.get::<Transform>(nowhere).is_none());
    assert_eq!([placed, nowhere].map(|one| world.zone_of(one)), [None; 2]);
    assert_eq!(world.zone_of(house), Some(zone(1)));
    assert_eq!(world.active_zone(), Some(zone(1)), "it stays what it is");
}

/// A traveller hung from something that has no place of its own stands where it says.
#[test]
fn a_traveller_under_a_folder_without_a_place_keeps_its_own() {
    let mut world = World::new();
    world.set_active_zone(Some(zone(1)));
    let folder = world.spawn(Name::new("Folder"));
    let player = stand(&mut world, "Player", at(3.0, 0.0, 1.0), Some(folder));
    world
        .add_component(player, traveller("player"))
        .expect("new");

    assert_eq!(world.let_travellers_off(zone(1)), [player]);

    assert_eq!(parent_of(&world, player), None);
    assert_eq!(world.get::<Transform>(player), Some(&at(3.0, 0.0, 1.0)));
}

/// **A traveller beneath another goes with it**: the rider stays in the saddle.
#[test]
fn a_traveller_beneath_another_goes_with_it() {
    let mut harbour = Harbour::new();
    let world = &mut harbour.world;
    let parrot = stand(world, "Parrot", at(0.0, 2.0, 0.0), Some(harbour.bag));
    world
        .add_component(parrot, traveller("parrot"))
        .expect("new");
    let stood = standing(world, parrot);

    assert_eq!(world.let_travellers_off(zone(1)), [harbour.captain]);

    assert_eq!(parent_of(world, parrot), Some(harbour.bag));
    assert_eq!(world.get::<Transform>(parrot), Some(&at(0.0, 2.0, 0.0)));
    assert_stands(world, parrot, stood);
    assert_eq!(world.zone_of(parrot), None);
}

/// Only the zone named lets its travellers off.
#[test]
fn the_travellers_of_other_zones_stay() {
    let Harbour {
        mut world,
        boat,
        captain,
        ..
    } = Harbour::new();
    world.set_active_zone(None);
    let player = world.spawn((at(0.0, 0.0, 0.0), traveller("player")));

    assert!(world.let_travellers_off(zone(2)).is_empty());

    assert_eq!(world.zone_of(captain), Some(zone(1)));
    assert_eq!(parent_of(&world, captain), Some(boat));
    assert_eq!(world.zone_of(player), None);
}

/// **A member let off alone is of no imprint**: the ship it was laid with stays behind. One
/// that is an imprint itself keeps its own members.
#[test]
fn a_member_let_off_without_its_root_is_no_member() {
    let mut harbour = Harbour::new();
    let world = &mut harbour.world;
    let stamp = AssetUUID::new_v5("stamps/ship.kstamp");
    let slot = |n| PersistentId::authored(n);
    let member = |root, n| Member {
        root,
        slot: slot(n),
    };
    let (boat, captain) = (harbour.boat, harbour.captain);
    world.add_component(boat, Imprint { stamp }).expect("new");
    world
        .add_component(harbour.chest, member(boat, 1))
        .expect("new");
    world.add_component(captain, member(boat, 2)).expect("new");
    world
        .add_component(captain, Imprint { stamp })
        .expect("new");
    world
        .add_component(harbour.bag, member(captain, 3))
        .expect("new");

    assert_eq!(world.let_travellers_off(zone(1)), [captain]);

    assert!(world.get::<Member>(captain).is_none(), "its root is gone");
    assert_eq!(world.get::<Imprint>(captain), Some(&Imprint { stamp }));
    assert_eq!(
        world.get::<Member>(harbour.bag),
        Some(&member(captain, 3)),
        "it leaves with its root"
    );
    let left = world.get::<Member>(harbour.chest);
    assert_eq!(left, Some(&member(boat, 1)), "it stays with its root");
}

/// **Every traveller is listed**, of a zone or the game's, by the identity it is met by.
#[test]
fn the_travellers_are_listed_by_the_identity_they_are_met_by() {
    let Harbour {
        mut world, captain, ..
    } = Harbour::new();
    world.set_active_zone(None);
    let nameless = world.spawn(Traveller::default());
    let own = world.persistent_id(nameless).expect("alive");

    let mut known = world.travellers();
    known.sort_unstable_by_key(|(entity, _)| number(*entity));

    let named = PersistentId::named("traveller:captain");
    assert_eq!(known, [(captain, named), (nameless, own)]);
    assert!(World::new().travellers().is_empty());
}
