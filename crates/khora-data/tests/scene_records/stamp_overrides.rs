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

//! An imprint in a scene: what the stamp says, except where the
//! scene's author changed it — across an edit of the stamp made since.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::script::ScriptValue;
use khora_data::ecs::{FieldKind, Imprint, Light, Name, Tag, Transform};
use khora_data::scene::lay_stamp;
use khora_data::scene::record::EntityRef;

use super::declared_components::{attach, declare_behavior, field, field_of, with_fields, NO_ONE};
use super::stamp_sample::*;
use super::subtree::references_in;
use super::*;

/// **The point of a link.** A scene holds an imprint it never changed; the
/// stamp's author then moves the barrel, renames the turret and switches
/// its light off. Opening the scene, the imprint shows every one of those
/// edits — it is the stamp, not a copy of it made at the time.
#[test]
fn an_imprint_follows_its_stamp_where_not_overridden() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let scene = save(&world, &library);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation = Vec3::new(0.0, 2.0, 0.0);
        let root = entity(stamp_world, turret.root);
        stamp_world.get_mut::<Name>(root).expect("named").0 = "Turret Mk2".into();
        stamp_world.get_mut::<Light>(root).expect("lit").enabled = false;
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));

    let root = entity(&loaded, imprint);
    let barrel = entity(&loaded, PersistentId::within(imprint, turret.barrel));
    assert_eq!(translation(&loaded, barrel), Vec3::new(0.0, 2.0, 0.0));
    assert_eq!(name(&loaded, root), "Turret Mk2");
    assert!(!loaded.get::<Light>(root).expect("lit").enabled);
    assert_eq!(
        loaded.get::<Imprint>(root),
        Some(&Imprint { stamp }),
        "the root still links to its stamp"
    );
}

/// The stamp gains a scope and loses its barrel after the scene was saved:
/// the imprint gains and loses them too — under the ids the imprint
/// derives for them.
#[test]
fn parts_the_stamp_gains_or_loses_reach_the_imprint() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let scene = save(&world, &library);

    let (edited_turret, scope) = edited(&turret.record, |stamp_world| {
        let root = entity(stamp_world, turret.root);
        let scope = stamp_world.spawn((Transform::identity(), Name::new("Scope")));
        stamp_world.set_parent(scope, Some(root));
        let scope = stamp_world.mark_authored(scope).expect("authored");
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world.despawn_subtree(barrel);
        scope
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));

    let root = entity(&loaded, imprint);
    let scope = entity(&loaded, PersistentId::within(imprint, scope));
    assert_eq!(name(&loaded, scope), "Scope");
    assert_eq!(parent(&loaded, scope), Some(root));
    assert_eq!(
        loaded.entity_with_id(PersistentId::within(imprint, turret.barrel)),
        None,
        "the barrel the stamp lost is gone from the imprint"
    );
    assert_eq!(loaded.iter_entities().count(), 3, "root, sight and scope");
}

/// The scene's author placed the imprint, renamed it and pushed its barrel
/// sideways; the stamp's author then raises the barrel, scales the turret,
/// renames it and switches its light off. Each value the scene changed keeps
/// the scene's; each it did not takes the stamp's new one. A position is one
/// value: the barrel stays where the scene pushed it, never at a mix of the two.
#[test]
fn an_override_survives_a_stamp_change() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 5.0;
    world
        .get_mut::<Transform>(root)
        .expect("placed")
        .translation = Vec3::new(10.0, 0.0, 0.0);
    world.get_mut::<Name>(root).expect("named").0 = "Gate turret".into();
    let scene = save(&world, &library);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation = Vec3::new(0.0, 2.0, 0.0);
        let root = entity(stamp_world, turret.root);
        stamp_world
            .get_mut::<Transform>(root)
            .expect("placed")
            .scale = Vec3::new(2.0, 2.0, 2.0);
        stamp_world.get_mut::<Name>(root).expect("named").0 = "Turret Mk2".into();
        stamp_world.get_mut::<Light>(root).expect("lit").enabled = false;
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));

    let root = entity(&loaded, imprint);
    let barrel = entity(&loaded, PersistentId::within(imprint, turret.barrel));
    assert_eq!(
        translation(&loaded, barrel),
        Vec3::new(5.0, 1.0, 0.0),
        "the scene's position, whole"
    );
    let placed = loaded.get::<Transform>(root).expect("placed");
    assert_eq!(
        placed.translation,
        Vec3::new(10.0, 0.0, 0.0),
        "the scene's placement"
    );
    assert_eq!(
        placed.scale,
        Vec3::new(2.0, 2.0, 2.0),
        "the stamp's new scale"
    );
    assert_eq!(name(&loaded, root), "Gate turret", "the scene's name");
    assert!(
        !loaded.get::<Light>(root).expect("lit").enabled,
        "the stamp's light, which the scene never touched"
    );
}

/// What the scene's author took out of an imprint stays out, and what they
/// put in stays in: a member deleted, a component removed from the root, a
/// component added to a member, and an entity of their own hung under a
/// member — across a stamp edit that still reaches what they left alone.
#[test]
fn removed_and_added_parts_of_an_imprint_persist() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));

    world.despawn_subtree(barrel);
    world
        .remove_component::<Light>(root)
        .expect("the light comes off");
    world
        .add_component(sight, Tag::from_iter(["armed"]))
        .expect("a tag attaches");
    let muzzle = world.spawn((Transform::identity(), Name::new("Muzzle")));
    world.set_parent(muzzle, Some(sight));
    let muzzle = world.mark_authored(muzzle).expect("authored");
    let scene = save(&world, &library);

    assert!(
        scene.entities.contains(&muzzle) && has_row(&scene, muzzle),
        "an entity the author added under an imprint is the scene's own"
    );

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let sight = entity(stamp_world, turret.sight);
        stamp_world
            .get_mut::<Transform>(sight)
            .expect("placed")
            .translation = Vec3::new(0.0, 0.0, 3.0);
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world.get_mut::<Name>(barrel).expect("named").0 = "Barrel Mk2".into();
        let root = entity(stamp_world, turret.root);
        stamp_world.get_mut::<Light>(root).expect("lit").enabled = false;
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));

    let root = entity(&loaded, imprint);
    let sight = entity(&loaded, PersistentId::within(imprint, turret.sight));
    assert_eq!(
        loaded.entity_with_id(PersistentId::within(imprint, turret.barrel)),
        None,
        "the deleted barrel stays deleted"
    );
    assert!(
        loaded.get::<Light>(root).is_none(),
        "the removed light stays removed"
    );
    assert!(
        loaded
            .get::<Tag>(sight)
            .is_some_and(|tag| tag.contains("armed")),
        "the added tag stays"
    );
    assert_eq!(
        translation(&loaded, sight),
        Vec3::new(0.0, 0.0, 3.0),
        "the stamp's edit reaches what the scene left alone"
    );
    let muzzle = entity(&loaded, muzzle);
    assert_eq!(name(&loaded, muzzle), "Muzzle");
    assert_eq!(
        parent(&loaded, muzzle),
        Some(sight),
        "still hung under the sight"
    );
    assert_eq!(loaded.iter_entities().count(), 3, "root, sight and muzzle");
}

/// A scene entity that refers to an entity inside an imprint refers to it
/// by the id the imprint derives for it — and that id is the same after
/// the stamp gained a part and its sight was moved and renamed, so the
/// reference still finds the sight. The stamp's own reference, the turret
/// aiming at its sight, finds the imprint's sight too.
#[test]
fn references_into_an_imprint_resolve_after_stamp_edit() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let sight_id = PersistentId::within(imprint, turret.sight);
    let sight = entity(&world, sight_id);
    declare_behavior(
        &mut world,
        "Guard",
        "ai/guard.erg",
        vec![field(
            "watch",
            FieldKind::Entity,
            ScriptValue::Entity(NO_ONE),
        )],
    );
    let guard = world.spawn((Transform::identity(), Name::new("Guard")));
    attach(
        &mut world,
        guard,
        "Guard",
        with_fields(&[("watch", ScriptValue::Entity(sight))]),
    );
    let guard = world.mark_authored(guard).expect("authored");
    let scene = save(&world, &library);

    let mut references = Vec::new();
    for page in &scene.pages {
        if let Some(row) = page.rows.iter().position(|row| *row == guard) {
            for column in &page.columns {
                references_in(&column[row], &mut references);
            }
        }
    }
    assert_eq!(
        references,
        vec![EntityRef::Id(sight_id)],
        "the guard names the sight by its id inside the imprint"
    );

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let root = entity(stamp_world, turret.root);
        let scope = stamp_world.spawn((Transform::identity(), Name::new("Scope")));
        stamp_world.set_parent(scope, Some(root));
        stamp_world.mark_authored(scope).expect("authored");
        let sight = entity(stamp_world, turret.sight);
        stamp_world
            .get_mut::<Transform>(sight)
            .expect("placed")
            .translation = Vec3::new(0.0, 0.0, 4.0);
        stamp_world.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));

    let sight = entity(&loaded, sight_id);
    assert_eq!(name(&loaded, sight), "Sight Mk2");
    let guard = entity(&loaded, guard);
    assert_eq!(
        field_of(&loaded, guard, "Guard", "watch"),
        Some(ScriptValue::Entity(sight)),
        "the scene's reference finds the sight"
    );
    let root = entity(&loaded, imprint);
    assert_eq!(
        field_of(&loaded, root, TURRET, "aim"),
        Some(ScriptValue::Entity(sight)),
        "the stamp's own reference finds the imprint's sight"
    );
}
