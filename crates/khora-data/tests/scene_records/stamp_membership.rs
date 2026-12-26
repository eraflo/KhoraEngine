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

//! Which imprint an entity belongs to, and what its stamp says of it: the
//! inspector's view of an imprint, read against the stamp as it is now.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_data::ecs::{Name, Transform};
use khora_data::scene::{imprint_of, lay_stamp, stamp_world, ImprintOf};

use super::stamp_sample::*;
use super::*;

/// A turret imprint placed in a world of its own.
struct Placed {
    world: World,
    library: Library,
    stamp: AssetUUID,
    turret: Turret,
    /// The imprint root, in `world`.
    root: EntityId,
    /// The imprint root's identity.
    imprint: PersistentId,
}

fn placed() -> Placed {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    Placed {
        world,
        library,
        stamp,
        turret,
        root,
        imprint,
    }
}

/// A tower imprint — a tower stamp holding a turret imprint — placed in a
/// world of its own.
struct Towered {
    world: World,
    library: Library,
    turret_stamp: AssetUUID,
    tower_stamp: AssetUUID,
    turret: Turret,
    /// The tower's root, in `world`.
    tower_root: EntityId,
    /// The nested turret's root, in `world`.
    turret_root: EntityId,
    /// The nested turret's root identity.
    nested: PersistentId,
}

fn towered() -> Towered {
    let turret = turret();
    let turret_stamp = AssetUUID::new();
    let tower_stamp = AssetUUID::new();
    let library = Library::default().with(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &library);
    let library = library.with(tower_stamp, tower.record.clone());
    let mut world = World::new();
    let tower_root = lay_stamp(&mut world, tower_stamp, &library).expect("the tower instantiates");
    let nested = PersistentId::within(id(&world, tower_root), tower.turret_root);
    let turret_root = entity(&world, nested);
    Towered {
        world,
        library,
        turret_stamp,
        tower_stamp,
        turret,
        tower_root,
        turret_root,
        nested,
    }
}

/// The root of an imprint and each entity the stamp put inside it belong
/// to that imprint: the root found from itself, the barrel and the sight
/// found through their parent.
#[test]
fn an_imprint_root_and_its_members_belong_to_the_imprint() {
    let placed = placed();
    let expected = Some(ImprintOf {
        root: placed.root,
        stamp: placed.stamp,
    });
    let barrel = entity(
        &placed.world,
        PersistentId::within(placed.imprint, placed.turret.barrel),
    );
    let sight = entity(
        &placed.world,
        PersistentId::within(placed.imprint, placed.turret.sight),
    );

    for (what, member) in [("root", placed.root), ("barrel", barrel), ("sight", sight)] {
        assert_eq!(
            imprint_of(&placed.world, member, &placed.library),
            expected,
            "the {what} belongs to the turret imprint"
        );
    }
}

/// Inside a tower, the turret's barrel and the turret's root belong to the
/// turret — the innermost imprint holding them — and the tower's root to
/// the tower.
#[test]
fn a_nested_member_belongs_to_its_innermost_imprint() {
    let towered = towered();
    let barrel = entity(
        &towered.world,
        PersistentId::within(towered.nested, towered.turret.barrel),
    );
    let turret = Some(ImprintOf {
        root: towered.turret_root,
        stamp: towered.turret_stamp,
    });

    assert_eq!(
        imprint_of(&towered.world, barrel, &towered.library),
        turret,
        "the nested barrel is the turret's"
    );
    assert_eq!(
        imprint_of(&towered.world, towered.turret_root, &towered.library),
        turret,
        "the nested turret's root is the turret's own"
    );
    assert_eq!(
        imprint_of(&towered.world, towered.tower_root, &towered.library),
        Some(ImprintOf {
            root: towered.tower_root,
            stamp: towered.tower_stamp,
        }),
        "the tower's root is the tower's"
    );
}

/// An entity the author hung under a member is the scene's own, not the
/// stamp's: it belongs to no imprint — under a plain imprint, and under a
/// member of an imprint nested in another.
#[test]
fn an_entity_the_author_hung_under_a_member_is_not_part_of_the_imprint() {
    let mut placed = placed();
    let sight = entity(
        &placed.world,
        PersistentId::within(placed.imprint, placed.turret.sight),
    );
    let muzzle = placed
        .world
        .spawn((Transform::identity(), Name::new("Muzzle")));
    placed.world.set_parent(muzzle, Some(sight));
    placed.world.mark_authored(muzzle).expect("authored");
    assert_eq!(
        imprint_of(&placed.world, muzzle, &placed.library),
        None,
        "an author's entity under the sight"
    );

    let mut towered = towered();
    let barrel = entity(
        &towered.world,
        PersistentId::within(towered.nested, towered.turret.barrel),
    );
    let flag = towered
        .world
        .spawn((Transform::identity(), Name::new("Flag")));
    towered.world.set_parent(flag, Some(barrel));
    towered.world.mark_authored(flag).expect("authored");
    assert_eq!(
        imprint_of(&towered.world, flag, &towered.library),
        None,
        "an author's entity under a nested member belongs neither to the turret nor to the tower"
    );
}

/// An entity that is no part of a stamp belongs to no imprint — a plain
/// one, and one an imprint hangs under: the walk goes up, never down.
#[test]
fn a_plain_entity_belongs_to_no_imprint() {
    let mut placed = placed();
    let lone = placed
        .world
        .spawn((Transform::identity(), Name::new("Lone")));
    placed.world.mark_authored(lone).expect("authored");
    let base = placed
        .world
        .spawn((Transform::identity(), Name::new("Base")));
    placed.world.mark_authored(base).expect("authored");
    placed.world.set_parent(placed.root, Some(base));

    assert_eq!(imprint_of(&placed.world, lone, &placed.library), None);
    assert_eq!(
        imprint_of(&placed.world, base, &placed.library),
        None,
        "the parent of an imprint root is not inside the imprint"
    );
}

/// The stamp's world holds the stamp's values under the imprint's own
/// identities: the barrel the scene pushed sideways and the root it renamed
/// are found there by their ids, as the stamp has them.
#[test]
fn the_stamp_world_holds_the_stamps_values_under_the_imprints_ids() {
    let mut placed = placed();
    let barrel_id = PersistentId::within(placed.imprint, placed.turret.barrel);
    let barrel = entity(&placed.world, barrel_id);
    placed
        .world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 5.0;
    placed.world.get_mut::<Name>(placed.root).expect("named").0 = "Gate turret".into();
    let imprint = ImprintOf {
        root: placed.root,
        stamp: placed.stamp,
    };

    let stamp = stamp_world(&placed.world, &imprint, &placed.library)
        .unwrap_or_else(|e| panic!("the stamp world does not build: {e}"));

    assert_eq!(stamp.iter_entities().count(), 3, "root, barrel and sight");
    assert_eq!(
        translation(&stamp, entity(&stamp, barrel_id)),
        Vec3::new(0.0, 1.0, 0.0),
        "the stamp's barrel, not the scene's override"
    );
    assert_eq!(
        name(&stamp, entity(&stamp, placed.imprint)),
        "Turret",
        "the root is known by the imprint root's id, with the stamp's name"
    );
    assert_eq!(
        translation(&placed.world, barrel),
        Vec3::new(5.0, 1.0, 0.0),
        "the live world keeps its override"
    );
}

/// An edit of the stamp made since the imprint was placed shows in the
/// stamp's world, though the live imprint has not been loaded again.
#[test]
fn the_stamp_world_follows_a_stamp_edit() {
    let placed = placed();
    let (edited_turret, ()) = edited(&placed.turret.record, |stamp_world| {
        let barrel = entity(stamp_world, placed.turret.barrel);
        stamp_world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation = Vec3::new(0.0, 2.0, 0.0);
    });
    let library = Library::default().with(placed.stamp, edited_turret);
    let imprint = ImprintOf {
        root: placed.root,
        stamp: placed.stamp,
    };

    let stamp = stamp_world(&placed.world, &imprint, &library)
        .unwrap_or_else(|e| panic!("the stamp world does not build: {e}"));

    let barrel = entity(
        &stamp,
        PersistentId::within(placed.imprint, placed.turret.barrel),
    );
    assert_eq!(translation(&stamp, barrel), Vec3::new(0.0, 2.0, 0.0));
}

/// The stamp world of a turret nested in a tower is the turret stamp's:
/// the raise the tower gives its turret is the tower's override, not the
/// turret stamp's value.
#[test]
fn the_stamp_world_of_a_nested_imprint_is_its_own_stamps() {
    let towered = towered();
    assert_eq!(
        translation(&towered.world, towered.turret_root),
        Vec3::new(0.0, 5.0, 0.0),
        "the tower raises its turret"
    );
    let imprint = ImprintOf {
        root: towered.turret_root,
        stamp: towered.turret_stamp,
    };

    let stamp = stamp_world(&towered.world, &imprint, &towered.library)
        .unwrap_or_else(|e| panic!("the stamp world does not build: {e}"));

    assert_eq!(stamp.iter_entities().count(), 3, "the turret's three");
    assert_eq!(
        translation(&stamp, entity(&stamp, towered.nested)),
        Vec3::ZERO,
        "the turret stamp's root stands at its origin"
    );
    let barrel = entity(
        &stamp,
        PersistentId::within(towered.nested, towered.turret.barrel),
    );
    assert_eq!(translation(&stamp, barrel), Vec3::new(0.0, 1.0, 0.0));
}

/// The stamp world of an imprint whose stamp cannot be read is
/// refused, not built empty.
#[test]
fn the_stamp_world_of_an_imprint_whose_stamp_is_gone_is_refused() {
    let placed = placed();
    let imprint = ImprintOf {
        root: placed.root,
        stamp: placed.stamp,
    };

    assert!(stamp_world(&placed.world, &imprint, &Library::default()).is_err());
}
