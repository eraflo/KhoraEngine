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
    capture_save, capture_subtree, collapse, compose, expand, instantiate_subtree, lay_stamp,
    lay_stamp_at, prepare_game, read_save_file, read_scene_file, serialize_subtree,
    write_save_file, write_scene_file,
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

/// The members of two imprints under one entity of the scene keep their places,
/// whichever order the author put them in and whatever the stamp becomes.
#[test]
fn members_keep_their_places_among_others_children() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let (renamed, ()) = edited(&turret.record, |world| {
        let barrel = entity(world, turret.barrel);
        world.get_mut::<Name>(barrel).expect("named").0 = "Barrel Mk2".into();
        let (root, sight) = (entity(world, turret.root), entity(world, turret.sight));
        assert!(world.set_parent(sight, Some(root)));
    });
    let edited = Library::default().with(stamp, renamed);

    let labels = ["first sight", "second sight", "lamp", "first barrel"];
    for order in orders_of(labels.len()) {
        let mut world = World::new();
        let shelf = world.spawn((Transform::identity(), Name::new("Shelf")));
        let shelf_id = world.mark_authored(shelf).expect("authored");
        let first = lay_stamp(&mut world, stamp, &library).expect("instantiates");
        let second = lay_stamp(&mut world, stamp, &library).expect("instantiates");
        let (first, second) = (id(&world, first), id(&world, second));
        let lamp = world.spawn((Transform::identity(), Name::new("Lamp")));
        let put = [
            entity(&world, PersistentId::within(first, turret.sight)),
            entity(&world, PersistentId::within(second, turret.sight)),
            lamp,
            entity(&world, PersistentId::within(first, turret.barrel)),
        ];
        world.mark_authored(lamp).expect("authored");
        for index in &order {
            assert!(world.set_parent(put[*index], Some(shelf)));
        }
        let expected: Vec<PersistentId> = order.iter().map(|i| id(&world, put[*i])).collect();
        let scene = save(&world, &library);

        for library in [&library, &edited] {
            let loaded = open(&scene, library);
            let shelf = entity(&loaded, shelf_id);
            let children = &loaded.get::<Children>(shelf).expect("it has children").0;
            let back: Vec<PersistentId> = children.iter().map(|c| id(&loaded, *c)).collect();
            let named: Vec<&str> = order.iter().map(|i| labels[*i]).collect();
            assert_eq!(back, expected, "put as {named:?}");
        }
    }
}

/// The children of `parent` in `world`, by identity, in their order.
fn child_ids(world: &World, parent: PersistentId) -> Vec<PersistentId> {
    let children = world.get::<Children>(entity(world, parent));
    let children = children.map_or(&[][..], |children| &children.0);
    children.iter().map(|child| id(world, *child)).collect()
}

/// Two turrets, and a lamp of their maker's own, in every order under one of
/// the entities `under` picks: a part of each turret sits there beside the lamp.
///
/// `check` is given the world, the parent and its children as they were put.
fn in_every_order(
    base: &World,
    library: &Library,
    stamp: AssetUUID,
    under: impl Fn(&World, [PersistentId; 2]) -> PersistentId,
    parts: impl Fn([PersistentId; 2]) -> [PersistentId; 3],
    check: impl Fn(&World, PersistentId, &[PersistentId]),
) {
    let base = capture_world(base).expect("captures");
    for order in orders_of(4) {
        let mut world = World::new();
        apply(&mut world, &base, Identity::Keep).expect("the base opens");
        let turrets = [(); 2].map(|()| {
            let root = world.reserver().reserve();
            lay_stamp_at(&mut world, root, stamp, library).expect("the turret instantiates");
            id(&world, root)
        });
        let lamp = world.spawn((Transform::identity(), Name::new("Lamp")));
        let lamp = id(&world, lamp);
        let [first, second, third] = parts(turrets);
        let put = [first, second, third, lamp];
        let parent = under(&world, turrets);
        let expected: Vec<PersistentId> = order.iter().map(|at| put[*at]).collect();
        for child in &expected {
            let (child, parent) = (entity(&world, *child), entity(&world, parent));
            assert!(world.set_parent(child, Some(parent)));
        }
        let children = child_ids(&world, parent);
        assert_eq!(children, expected, "as they were put");
        check(&world, parent, &expected);
    }
}

/// Parts of turrets the game made, hung under an entity of its level, whose own
/// child comes first: saved in every encoding, each keeps its place.
#[test]
fn parts_hung_under_an_entity_of_the_level_keep_their_places_in_a_game_save() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut base = World::new();
    let shelf = base.spawn((Transform::identity(), Name::new("Shelf")));
    let book = base.spawn((Transform::identity(), Name::new("Book")));
    assert!(base.set_parent(book, Some(shelf)));
    let shelf = base.mark_authored(shelf).expect("authored");
    let book = base.mark_authored(book).expect("authored");
    let level = capture_world(&base).expect("captures");
    base.despawn(entity(&base, book));

    let parts = |[first, second]: [PersistentId; 2]| {
        [
            PersistentId::within(first, turret.sight),
            PersistentId::within(second, turret.sight),
            PersistentId::within(first, turret.barrel),
        ]
    };
    in_every_order(
        &base,
        &library,
        stamp,
        |_, _| shelf,
        parts,
        |world, _, put| {
            // The level's own child is there, between the second part and the third.
            let mut world_with_book = World::new();
            let record = capture_world(world).expect("captures");
            apply(&mut world_with_book, &record, Identity::Keep).expect("opens");
            let book_there = world_with_book.spawn((Transform::identity(), Name::new("Book")));
            world_with_book.set_persistent_id(book_there, book);
            let under = |world: &World, id| entity(world, id);
            let mut expected = put.to_vec();
            expected.insert(2, book);
            for child in &expected {
                let (child, shelf) = (
                    under(&world_with_book, *child),
                    under(&world_with_book, shelf),
                );
                assert!(world_with_book.set_parent(child, None));
                assert!(world_with_book.set_parent(child, Some(shelf)));
            }
            assert_eq!(child_ids(&world_with_book, shelf), expected, "premise");

            let save = capture_save(&world_with_book, AssetUUID::new(), &level, &library)
                .expect("the game saves");
            assert_eq!(save.imprints.len(), 2, "both are links");
            for (name, encoding) in every_encoding() {
                let file = write_save_file(&save, encoding).expect("writes");
                let read = read_save_file(&file).expect("reads");
                let mut loaded = World::new();
                compose(&level, &read, &library)
                    .and_then(|record| prepare_game(&mut loaded, &record))
                    .unwrap_or_else(|e| panic!("{name}: {e}"))
                    .commit(&mut loaded, Identity::Keep);
                assert_eq!(child_ids(&loaded, shelf), expected, "{name}");
            }
        },
    );
}

/// Parts of one turret hung under the barrel of another, beside a part of its
/// own: a scene and a game save keep every place, and so does saving again.
#[test]
fn parts_hung_under_another_imprints_part_keep_their_places() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let barrel =
        |_: &World, [first, _]: [PersistentId; 2]| PersistentId::within(first, turret.barrel);
    let parts = |[first, second]: [PersistentId; 2]| {
        [
            PersistentId::within(second, turret.sight),
            PersistentId::within(first, turret.sight),
            PersistentId::within(second, turret.barrel),
        ]
    };
    let base = World::new();
    in_every_order(
        &base,
        &library,
        stamp,
        barrel,
        parts,
        |world, barrel, put| {
            let scene = save(world, &library);
            assert_eq!(scene.imprints.len(), 2, "both are links");
            for (name, encoding) in every_encoding() {
                let opened = open(&through(&scene, name, encoding), &library);
                assert_eq!(child_ids(&opened, barrel), put, "{name}");
                let again = open(&save(&opened, &library), &library);
                assert_eq!(child_ids(&again, barrel), put, "{name}: saved again");
            }

            let level = SceneRecord::default();
            let game = capture_save(world, AssetUUID::new(), &level, &library).expect("saves");
            let mut loaded = World::new();
            compose(&level, &game, &library)
                .and_then(|record| prepare_game(&mut loaded, &record))
                .unwrap_or_else(|e| panic!("the game does not load: {e}"))
                .commit(&mut loaded, Identity::Keep);
            assert_eq!(child_ids(&loaded, barrel), put, "a game save");
        },
    );
}

/// Every order of the numbers below `count`.
fn orders_of(count: usize) -> Vec<Vec<usize>> {
    let Some(last) = count.checked_sub(1) else {
        return vec![Vec::new()];
    };
    let mut orders = Vec::new();
    for shorter in orders_of(last) {
        for at in 0..count {
            let mut order = shorter.clone();
            order.insert(at, last);
            orders.push(order);
        }
    }
    orders
}

/// The entities of `world` without a parent, in the order a capture lists them.
fn roots(world: &World) -> Vec<PersistentId> {
    let record = capture_world(world).expect("captures");
    let is_root = |id: &PersistentId| parent(world, entity(world, *id)).is_none();
    record.entities.into_iter().filter(is_root).collect()
}

/// A member the author took out of its imprint, a root now, keeps the place it
/// has among the others: first, between them or last.
#[test]
fn a_member_made_a_root_keeps_its_place_among_the_roots() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    let sight = PersistentId::within(imprint, turret.sight);
    let member = entity(&world, sight);
    assert!(world.set_parent(member, None));
    let lamp = world.spawn((Transform::identity(), Name::new("Lamp")));
    let lamp = world.mark_authored(lamp).expect("authored");
    let captured = capture_world(&world).expect("captures");

    for order in orders_of(3) {
        let placed: Vec<PersistentId> = order.iter().map(|i| [imprint, sight, lamp][*i]).collect();
        // The roots of a world are in the order it was loaded in.
        let mut record = captured.clone();
        record.entities.retain(|id| !placed.contains(id));
        record.entities.splice(0..0, placed.iter().copied());
        let mut world = World::new();
        apply(&mut world, &record, Identity::Keep).expect("loads");
        assert_eq!(roots(&world), placed, "the scene as its author left it");

        let loaded = open(&save(&world, &library), &library);

        assert_eq!(roots(&loaded), placed);
        assert_eq!(parent(&loaded, entity(&loaded, sight)), None);
    }
}

/// The author moved a member out of an imprint; the stamp's author then puts
/// the others in another order. The imprint follows them, and only the member
/// moved out stays where the scene has it.
#[test]
fn an_imprint_a_member_left_still_takes_the_order_of_its_stamp() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let (scoped, ()) = edited(&turret.record, |world| {
        let scope = world.spawn((Transform::identity(), Name::new("Scope")));
        let root = entity(world, turret.root);
        assert!(world.set_parent(scope, Some(root)));
        world.mark_authored(scope).expect("authored");
    });
    let library = Library::default().with(stamp, scoped.clone());
    let mut world = World::new();
    let shelf = world.spawn((Transform::identity(), Name::new("Shelf")));
    let shelf_id = world.mark_authored(shelf).expect("authored");
    let root = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let imprint = id(&world, root);
    assert_eq!(child_names(&world, root), ["Barrel", "Sight", "Scope"]);
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));
    assert!(world.set_parent(sight, Some(shelf)));
    let scene = save(&world, &library);

    let (reordered, ()) = edited(&scoped, |world| {
        let (root, barrel) = (entity(world, turret.root), entity(world, turret.barrel));
        assert!(world.set_parent(barrel, Some(root)));
    });
    let loaded = open(&scene, &Library::default().with(stamp, reordered));

    let children = |id| child_names(&loaded, entity(&loaded, id));
    assert_eq!(children(imprint), ["Scope", "Barrel"]);
    assert_eq!(children(shelf_id), ["Sight"]);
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
