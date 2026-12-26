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

//! The shape an author gives an imprint in a scene — where its
//! entities hang, in which order, what the scene's own entities do around
//! them — as a save and a load keep it.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::scene::SceneFile;
use khora_core::script::ScriptValue;
use khora_data::ecs::{FieldKind, Imprint, Name, Transform};
use khora_data::scene::{
    capture_subtree, collapse, expand, instantiate_subtree, lay_stamp, read_scene_file,
    serialize_subtree, write_scene_file,
};

use super::declared_components::{
    attach, declare_behavior, field, field_of, set_field, with_fields, NO_ONE,
};
use super::stamp_sample::*;
use super::*;

/// The names of `entity`'s children, in their `Children` order.
fn child_names(world: &World, entity: EntityId) -> Vec<String> {
    world
        .get::<Children>(entity)
        .map(|children| children.0.iter().map(|child| name(world, *child)).collect())
        .unwrap_or_default()
}

/// The author hangs a muzzle of their own under an imprint root, then moves
/// the barrel behind it: the root's children read sight, muzzle, barrel.
/// Saved and opened again, the root's children keep that order — sibling
/// order is the scene's, members and the author's additions alike.
#[test]
fn sibling_order_between_members_and_added_children_survives_a_save() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let muzzle = world.spawn((Transform::identity(), Name::new("Muzzle")));
    world.set_parent(muzzle, Some(root));
    world.mark_authored(muzzle).expect("authored");
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    assert!(
        world.set_parent(barrel, Some(root)),
        "the barrel moves last"
    );
    let before = child_names(&world, root);
    assert_eq!(before, ["Sight", "Muzzle", "Barrel"]);

    let loaded = open(&save(&world, &library), &library);

    assert_eq!(child_names(&loaded, entity(&loaded, imprint)), before);
}

/// The author moves the sight out of its imprint, under the level the
/// imprint hangs from, after a lamp of their own: the level's children read
/// turret, lamp, sight. Saved and opened again, they keep that order.
#[test]
fn a_member_moved_out_of_its_imprint_keeps_its_place_among_siblings() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    let level = {
        let id = world.mark_authored(level).expect("authored");
        entity(&world, id)
    };
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    world.set_parent(root, Some(level));
    let imprint = id(&world, root);
    let lamp = world.spawn((Transform::identity(), Name::new("Lamp")));
    world.set_parent(lamp, Some(level));
    world.mark_authored(lamp).expect("authored");
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));
    assert!(world.set_parent(sight, Some(level)), "the sight moves out");
    let before = child_names(&world, level);
    assert_eq!(before, ["Turret", "Lamp", "Sight"]);
    let level_id = id(&world, level);

    let loaded = open(&save(&world, &library), &library);

    assert_eq!(child_names(&loaded, entity(&loaded, level_id)), before);
    let sight = entity(&loaded, PersistentId::within(imprint, turret.sight));
    assert_eq!(parent(&loaded, sight), Some(entity(&loaded, level_id)));
}

/// A stamp variant — a stamp saved from an imprint of another, its root
/// itself an imprint — is instantiated as an imprint of the variant: the
/// variant's own change on top of the base stamp, the base's later edits
/// reaching what neither changed, and a scene holding it collapsing back to
/// itself.
#[test]
fn a_stamp_variant_follows_its_base_stamp() {
    let turret = turret();
    let (base, variant) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default().with(base, turret.record.clone());
    let mut author = World::new();
    let made = lay_stamp(&mut author, base, &library).expect("the turret instantiates");
    let sight = entity(
        &author,
        PersistentId::within(id(&author, made), turret.sight),
    );
    author.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
    let variant_record = collapse(
        &capture_subtree(&author, made).expect("the variant captures"),
        &library,
    )
    .expect("the variant collapses");
    let library = library.with(variant, variant_record);

    let mut world = World::new();
    let root = lay_stamp(&mut world, variant, &library).expect("the variant instantiates");
    let imprint = id(&world, root);
    assert_eq!(world.iter_entities().count(), 3);
    assert_eq!(
        world.get::<Imprint>(root),
        Some(&Imprint { stamp: variant })
    );
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));
    assert_eq!(name(&world, sight), "Sight Mk2", "the variant's change");
    let scene = save(&world, &library);
    assert_eq!(scene.imprints.len(), 1, "{:?}", scene.imprints);
    assert_eq!(scene.imprints[0].stamp, variant);
    let again = collapse(&expand(&scene, &library).expect("expands"), &library).expect("collapses");
    assert_eq!(again, scene, "collapse undoes expand");

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world.get_mut::<Name>(barrel).expect("named").0 = "Barrel Mk2".into();
    });
    let loaded = open(&scene, &library.clone().with(base, edited_turret));
    let barrel = entity(&loaded, PersistentId::within(imprint, turret.barrel));
    let sight = entity(&loaded, PersistentId::within(imprint, turret.sight));
    assert_eq!(name(&loaded, barrel), "Barrel Mk2", "the base's edit");
    assert_eq!(name(&loaded, sight), "Sight Mk2", "the variant's change");
}

/// Duplicating the turret nested in a tower imprint copies it as a turret
/// imprint of its own, with what the tower and the scene changed on it.
#[test]
fn a_nested_imprint_duplicates_as_an_imprint_with_its_overrides() {
    let turret = turret();
    let turret_stamp = AssetUUID::new();
    let tower_stamp = AssetUUID::new();
    let library = Library::default().with(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &library);
    let library = library.with(tower_stamp, tower.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, tower_stamp, &library).expect("instantiates");
    let nested = PersistentId::within(id(&world, root), tower.turret_root);
    let barrel = entity(&world, PersistentId::within(nested, turret.barrel));
    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 7.0;

    let bytes = serialize_subtree(&world, entity(&world, nested), &library).expect("writes");
    let copy = instantiate_subtree(&mut world, &bytes, &library).expect("instantiates");

    let copied = id(&world, copy);
    assert_eq!(
        world.get::<Imprint>(copy),
        Some(&Imprint {
            stamp: turret_stamp
        })
    );
    assert_eq!(translation(&world, copy), Vec3::new(0.0, 5.0, 0.0));
    let barrel = entity(&world, PersistentId::within(copied, turret.barrel));
    assert_eq!(translation(&world, barrel), Vec3::new(7.0, 1.0, 0.0));
    assert_eq!(parent(&world, barrel), Some(copy));
    assert_eq!(world.iter_entities().count(), 4 + 3);
}

/// An imprint's override that points out of it — the turret aiming at a
/// guard of the scene — is kept by the scene, through its file, and after a
/// stamp edit still finds the guard.
#[test]
fn a_reference_from_an_imprint_to_the_scene_survives_a_file_and_a_stamp_edit() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let guard = world.spawn((Transform::identity(), Name::new("Guard")));
    let guard_id = world.mark_authored(guard).expect("authored");
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    let target = entity(&world, guard_id);
    set_field(&mut world, root, TURRET, "aim", ScriptValue::Entity(target));
    let scene = save(&world, &library);
    for encoding in [
        &CompactEncoding as &dyn SceneEncoding,
        &TextEncoding,
        &MsgPackEncoding,
    ] {
        let file = write_scene_file(&scene, encoding).expect("writes");
        let file = SceneFile::from_bytes(&file.to_bytes()).expect("parses");
        let read = read_scene_file(&file).expect("reads");

        let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
            let sight = entity(stamp_world, turret.sight);
            stamp_world.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
        });
        let loaded = open(&read, &Library::default().with(stamp, edited_turret));
        let root = entity(&loaded, imprint);
        assert_eq!(
            field_of(&loaded, root, TURRET, "aim"),
            Some(ScriptValue::Entity(entity(&loaded, guard_id))),
            "{}",
            encoding.id()
        );
    }
}

/// The author hangs a muzzle under the barrel and has a guard watch the
/// barrel; the stamp's author then deletes the barrel. The scene still
/// opens: the muzzle and the guard are the scene's own.
#[test]
fn a_scene_opens_after_its_stamp_loses_what_the_scene_hangs_from() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    let muzzle = world.spawn((Transform::identity(), Name::new("Muzzle")));
    world.set_parent(muzzle, Some(barrel));
    let muzzle = world.mark_authored(muzzle).expect("authored");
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
        with_fields(&[("watch", ScriptValue::Entity(barrel))]),
    );
    let guard = world.mark_authored(guard).expect("authored");
    let scene = save(&world, &library);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world.despawn_subtree(barrel);
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));
    assert_eq!(name(&loaded, entity(&loaded, muzzle)), "Muzzle");
    assert_eq!(name(&loaded, entity(&loaded, guard)), "Guard");
}

/// The author deletes the barrel from an imprint; the stamp's author then
/// hangs a muzzle under the barrel. The barrel's subtree stays deleted in the
/// imprint — the muzzle does not turn up loose, hanging from nothing.
#[test]
fn a_part_the_stamp_adds_under_a_deleted_member_stays_out() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    world.despawn_subtree(barrel);
    let scene = save(&world, &library);

    let (edited_turret, muzzle) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        let muzzle = stamp_world.spawn((Transform::identity(), Name::new("Muzzle")));
        stamp_world.set_parent(muzzle, Some(barrel));
        stamp_world.mark_authored(muzzle).expect("authored")
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));

    assert_eq!(
        loaded.entity_with_id(PersistentId::within(imprint, muzzle)),
        None,
        "the muzzle hangs from the deleted barrel"
    );
    assert_eq!(loaded.iter_entities().count(), 2, "the root and the sight");
}

/// The stamp's author moves the barrel behind the sight. An imprint the
/// scene never reordered follows: its root's children read sight, barrel —
/// the stamp's order, as every other part of the stamp the scene left
/// alone.
#[test]
fn an_imprint_takes_the_sibling_order_of_its_stamp_where_it_kept_it() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    assert_eq!(child_names(&world, root), ["Barrel", "Sight"]);
    let scene = save(&world, &library);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let root = entity(stamp_world, turret.root);
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world.set_parent(barrel, Some(root));
    });
    let loaded = open(
        &scene,
        &Library::default().with(stamp, edited_turret.clone()),
    );

    let mut fresh = World::new();
    let fresh_root = lay_stamp(
        &mut fresh,
        stamp,
        &Library::default().with(stamp, edited_turret),
    )
    .expect("instantiates");
    assert_eq!(child_names(&fresh, fresh_root), ["Sight", "Barrel"]);
    assert_eq!(
        child_names(&loaded, entity(&loaded, imprint)),
        ["Sight", "Barrel"]
    );
}

/// Two imprints under one level, each with its sight moved out under the
/// level, after a lamp of the author's: the level's children read turret,
/// turret, sight of the second, lamp, sight of the first. Saved and opened
/// again, both imprints' moved members and the lamp keep those places.
#[test]
fn members_of_two_imprints_moved_under_one_parent_keep_their_order() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    let level_id = world.mark_authored(level).expect("authored");
    let level = entity(&world, level_id);
    let mut imprints = Vec::new();
    for _ in 0..2 {
        let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
        world.set_parent(root, Some(level));
        imprints.push(id(&world, root));
    }
    let sight_of =
        |world: &World, imprint| entity(world, PersistentId::within(imprint, turret.sight));
    let (first, second) = (sight_of(&world, imprints[0]), sight_of(&world, imprints[1]));
    world.get_mut::<Name>(first).expect("named").0 = "First sight".into();
    world.get_mut::<Name>(second).expect("named").0 = "Second sight".into();
    assert!(world.set_parent(second, Some(level)));
    let lamp = world.spawn((Transform::identity(), Name::new("Lamp")));
    world.set_parent(lamp, Some(level));
    world.mark_authored(lamp).expect("authored");
    assert!(world.set_parent(first, Some(level)));
    let before = child_names(&world, level);
    assert_eq!(
        before,
        ["Turret", "Turret", "Second sight", "Lamp", "First sight"]
    );

    let loaded = open(&save(&world, &library), &library);

    assert_eq!(child_names(&loaded, entity(&loaded, level_id)), before);
}

/// The sight of one imprint moved under the barrel of another, beside a
/// muzzle the author hung there, then put first: the barrel's children read
/// sight, muzzle. Saved and opened again, they still do.
#[test]
fn a_parents_children_spanning_two_imprints_keep_their_order() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let a = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let b = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let (a, b) = (id(&world, a), id(&world, b));
    let barrel = entity(&world, PersistentId::within(b, turret.barrel));
    let sight = entity(&world, PersistentId::within(a, turret.sight));
    let muzzle = world.spawn((Transform::identity(), Name::new("Muzzle")));
    world.set_parent(muzzle, Some(barrel));
    world.mark_authored(muzzle).expect("authored");
    assert!(world.set_parent(sight, Some(barrel)));
    assert!(
        world.set_parent(muzzle, Some(barrel)),
        "the muzzle moves last"
    );
    let before = child_names(&world, barrel);
    assert_eq!(before, ["Sight", "Muzzle"]);

    let loaded = open(&save(&world, &library), &library);
    let barrel = entity(&loaded, PersistentId::within(b, turret.barrel));
    assert_eq!(child_names(&loaded, barrel), before);
}

/// The author reordered an imprint root's children around a muzzle of
/// their own; the stamp's author then deletes the barrel. The imprint
/// opens with the barrel gone and the rest in the author's order.
#[test]
fn a_sibling_order_naming_a_member_the_stamp_lost_still_opens() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    let muzzle = world.spawn((Transform::identity(), Name::new("Muzzle")));
    world.set_parent(muzzle, Some(root));
    world.mark_authored(muzzle).expect("authored");
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));
    assert!(world.set_parent(sight, Some(root)), "the sight moves last");
    assert_eq!(child_names(&world, root), ["Barrel", "Muzzle", "Sight"]);
    let scene = save(&world, &library);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world.despawn_subtree(barrel);
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));
    assert_eq!(
        child_names(&loaded, entity(&loaded, imprint)),
        ["Muzzle", "Sight"]
    );
}
