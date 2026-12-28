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

//! Imprints as a scene keeps them — a link, not a copy — and as the
//! tools make them: instantiated, copied, nested.

use std::collections::HashSet;

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::scene::SceneFile;
use khora_core::script::ScriptValue;
use khora_data::ecs::{Imprint, Name, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    collapse, expand, expand_reporting, instantiate_subtree, lay_stamp, read_scene_file,
    serialize_subtree,
};

use super::declared_components::field_of;
use super::stamp_sample::*;
use super::*;

/// A scene holding a turret imprint under a plain level entity, its
/// barrel pushed sideways: the world, the imprint root's id, the level.
struct Placed {
    world: World,
    imprint: PersistentId,
    level: EntityId,
}

fn placed(turret: &Turret, stamp: AssetUUID, library: &Library) -> Placed {
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    world.mark_authored(level).expect("authored");
    let root = lay_stamp(&mut world, stamp, library).expect("the turret instantiates");
    world.set_parent(root, Some(level));
    let imprint = id(&world, root);
    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 3.0;
    Placed {
        world,
        imprint,
        level,
    }
}

/// Instantiating a stamp links the imprint: its root carries the link,
/// takes a fresh authored id of its own — the stamp's root *is* the imprint
/// root, not an entity under it — and every other entity of the stamp is
/// there under the id derived from that root, wired as in the stamp.
#[test]
fn instantiating_a_stamp_links_the_imprint() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();

    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");

    let imprint = id(&world, root);
    assert!(!imprint.is_created(), "an imprint is authored");
    assert_ne!(imprint, turret.root, "the imprint root takes a fresh id");
    assert_eq!(world.get::<Imprint>(root), Some(&Imprint { stamp }));
    assert_eq!(
        name(&world, root),
        "Turret",
        "the stamp's root is the imprint root"
    );
    assert_eq!(
        world.entity_with_id(PersistentId::within(imprint, turret.root)),
        None,
        "no entity stands for the stamp's root under the imprint"
    );
    assert_eq!(
        world.iter_entities().count(),
        3,
        "the stamp's three entities"
    );

    let barrel = entity(&world, PersistentId::within(imprint, turret.barrel));
    let sight = entity(&world, PersistentId::within(imprint, turret.sight));
    assert_eq!(name(&world, barrel), "Barrel");
    assert_eq!(parent(&world, barrel), Some(root));
    assert_eq!(parent(&world, sight), Some(root));
    assert_eq!(
        field_of(&world, root, TURRET, "aim"),
        Some(ScriptValue::Entity(sight)),
        "a reference inside the stamp points inside the imprint"
    );
    for member in [barrel, sight] {
        assert!(
            world.get::<Imprint>(member).is_none(),
            "only the root carries the link"
        );
    }
}

/// An imprint made by `lay_stamp` stays linked through a save and
/// a load: an edit of the stamp made in between reaches it.
#[test]
fn an_instantiated_stamp_takes_a_later_stamp_edit() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let root = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    let imprint = id(&world, root);
    let scene = save(&world, &library);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let sight = entity(stamp_world, turret.sight);
        stamp_world.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
    });
    let loaded = open(&scene, &Library::default().with(stamp, edited_turret));
    let sight = entity(&loaded, PersistentId::within(imprint, turret.sight));
    assert_eq!(name(&loaded, sight), "Sight Mk2");
}

/// A scene keeps an imprint as a link: one imprint record naming the root
/// and the stamp, and no row — in any page — for the root or anything the
/// stamp brings. The level the imprint hangs from is an ordinary entity.
#[test]
fn a_scene_keeps_an_imprint_as_a_link() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let placed = placed(&turret, stamp, &library);

    let scene = save(&placed.world, &library);

    assert_eq!(scene.imprints.len(), 1, "{:?}", scene.imprints);
    assert_eq!(scene.imprints[0].root, placed.imprint);
    assert_eq!(scene.imprints[0].stamp, stamp);
    for member in [
        placed.imprint,
        PersistentId::within(placed.imprint, turret.barrel),
        PersistentId::within(placed.imprint, turret.sight),
    ] {
        assert!(
            !has_row(&scene, member),
            "the scene holds a row of {member:?}"
        );
    }
    for member in [turret.barrel, turret.sight] {
        assert!(
            !scene
                .entities
                .contains(&PersistentId::within(placed.imprint, member)),
            "the scene lists a member of the imprint"
        );
    }
    let level = id(&placed.world, placed.level);
    assert!(scene.entities.contains(&level) && has_row(&scene, level));
}

/// An expanded scene can always be collapsed again — the ids say who belongs
/// to which imprint — and collapsing it gives back the very record it was
/// expanded from. Expanded, it links to nothing and holds every member.
#[test]
fn collapsing_an_expanded_scene_gives_it_back() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut placed = placed(&turret, stamp, &library);
    let sight = entity(
        &placed.world,
        PersistentId::within(placed.imprint, turret.sight),
    );
    let muzzle = placed
        .world
        .spawn((Transform::identity(), Name::new("Muzzle")));
    placed.world.set_parent(muzzle, Some(sight));
    placed.world.mark_authored(muzzle).expect("authored");
    let scene = save(&placed.world, &library);

    let expanded = expand(&scene, &library).expect("the scene expands");
    assert!(expanded.imprints.is_empty());
    for member in [turret.barrel, turret.sight] {
        assert!(has_row(
            &expanded,
            PersistentId::within(placed.imprint, member)
        ));
    }
    assert!(has_row(&expanded, placed.imprint));

    let again = collapse(&expanded, &library).expect("the expanded scene collapses");
    assert_eq!(again, scene, "collapse undoes expand");
}

/// Two imprints of one stamp share no id, and an override on one is not
/// an override on the other: after a stamp edit, the one the author
/// moved keeps its position, and says the stamp's moved too; the other follows.
#[test]
fn two_imprints_of_one_stamp_are_independent() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut world = World::new();
    let first = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let second = lay_stamp(&mut world, stamp, &library).expect("instantiates");
    let (first, second) = (id(&world, first), id(&world, second));
    assert_ne!(first, second);
    let ids: HashSet<PersistentId> = world.iter_entities().map(|e| id(&world, e)).collect();
    assert_eq!(
        ids.len(),
        6,
        "two imprints, three entities each, no id shared"
    );

    let barrel = entity(&world, PersistentId::within(first, turret.barrel));
    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 3.0;
    let scene = save(&world, &library);
    assert_eq!(scene.imprints.len(), 2);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation
            .y = 2.0;
    });
    let library = Library::default().with(stamp, edited_turret);
    let loaded = open(&scene, &library);
    let barrel_of = |imprint| entity(&loaded, PersistentId::within(imprint, turret.barrel));
    assert_eq!(
        translation(&loaded, barrel_of(first)),
        Vec3::new(3.0, 1.0, 0.0)
    );
    assert_eq!(
        translation(&loaded, barrel_of(second)),
        Vec3::new(0.0, 2.0, 0.0)
    );
    let (_, report) = expand_reporting(&scene, &library).expect("the scene expands");
    let both_moved = ReportEntry {
        entity: Some(PersistentId::within(first, turret.barrel)),
        component: Some("Transform".to_owned()),
        path: "translation".to_owned(),
        kind: ReportKind::BothChanged,
    };
    assert_eq!(report, [both_moved]);
}

/// A tower stamp holds a turret imprint. Placed in a scene, the turret's
/// entities are derived twice — from the scene's tower to the turret root,
/// from there to the member — and each root links to its own stamp. The
/// scene keeps one link, the tower's; an override it makes deep inside the
/// nested turret survives an edit of the turret stamp, which reaches every
/// value the scene and the tower left alone.
#[test]
fn nested_imprints_compose_and_follow_their_stamps() {
    let turret = turret();
    let turret_stamp = AssetUUID::new();
    let tower_stamp = AssetUUID::new();
    let library = Library::default().with(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &library);
    assert_eq!(
        tower.record.imprints.len(),
        1,
        "the tower keeps its turret as a link"
    );
    assert_eq!(tower.record.imprints[0].stamp, turret_stamp);
    assert_eq!(tower.record.imprints[0].root, tower.turret_root);
    let library = library.with(tower_stamp, tower.record.clone());

    let mut world = World::new();
    let root = lay_stamp(&mut world, tower_stamp, &library).expect("the tower instantiates");
    let imprint = id(&world, root);
    let nested = PersistentId::within(imprint, tower.turret_root);
    let nested_barrel = PersistentId::within(nested, turret.barrel);
    let turret_root = entity(&world, nested);
    let barrel = entity(&world, nested_barrel);
    assert_eq!(
        world.iter_entities().count(),
        4,
        "the tower and its turret's three"
    );
    assert_eq!(parent(&world, barrel), Some(turret_root));
    assert_eq!(parent(&world, turret_root), Some(root));
    assert_eq!(
        world.get::<Imprint>(root),
        Some(&Imprint { stamp: tower_stamp })
    );
    assert_eq!(
        world.get::<Imprint>(turret_root),
        Some(&Imprint {
            stamp: turret_stamp
        })
    );
    assert_eq!(
        translation(&world, turret_root),
        Vec3::new(0.0, 5.0, 0.0),
        "the tower's override on its turret"
    );

    world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation
        .x = 7.0;
    let scene = save(&world, &library);
    assert_eq!(
        scene.imprints.len(),
        1,
        "the nested turret is part of the tower's link"
    );
    assert_eq!(scene.imprints[0].stamp, tower_stamp);

    let (edited_turret, ()) = edited(&turret.record, |stamp_world| {
        let barrel = entity(stamp_world, turret.barrel);
        stamp_world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation = Vec3::new(0.0, 2.0, 0.0);
        stamp_world.get_mut::<Name>(barrel).expect("named").0 = "Barrel Mk2".into();
    });
    let library = library.with(turret_stamp, edited_turret);
    let loaded = open(&scene, &library);

    let barrel = entity(&loaded, nested_barrel);
    assert_eq!(translation(&loaded, barrel), Vec3::new(7.0, 1.0, 0.0));
    assert_eq!(name(&loaded, barrel), "Barrel Mk2");
    assert_eq!(
        translation(&loaded, entity(&loaded, nested)),
        Vec3::new(0.0, 5.0, 0.0),
        "the tower's override still holds"
    );
}

/// Copying a subtree that holds an imprint — the editor's duplicate, a
/// stamp saved from it — writes the imprint as a link and brings it back
/// as an imprint of the same stamp: plain entities and the imprint root
/// take fresh ids, the members the ids derived from the new root, and the
/// overrides come along.
#[test]
fn a_copied_subtree_keeps_its_imprints_linked() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record.clone());
    let mut placed = placed(&turret, stamp, &library);
    let original_root = entity(&placed.world, placed.imprint);

    let bytes = serialize_subtree(&placed.world, placed.level, &library).expect("the level writes");
    let file = SceneFile::from_bytes(&bytes).expect("a scene file");
    let written = read_scene_file(&file).expect("the file reads");
    assert_eq!(written.imprints.len(), 1, "the turret is written as a link");
    assert_eq!(written.imprints[0].stamp, stamp);
    assert!(!has_row(
        &written,
        PersistentId::within(placed.imprint, turret.barrel)
    ));

    for (copied, root_of) in [(placed.level, true), (original_root, false)] {
        let bytes = serialize_subtree(&placed.world, copied, &library).expect("writes");
        let copy = instantiate_subtree(&mut placed.world, &bytes, &library).expect("instantiates");
        let imprint_root = if root_of {
            let level = id(&placed.world, placed.level);
            assert_ne!(id(&placed.world, copy), level, "the copied level is new");
            let children = placed
                .world
                .get::<khora_data::ecs::Children>(copy)
                .expect("the copied level has its turret")
                .0
                .clone();
            assert_eq!(children.len(), 1);
            children[0]
        } else {
            copy
        };
        let copied_imprint = id(&placed.world, imprint_root);
        assert_ne!(copied_imprint, placed.imprint, "the copy is a new imprint");
        assert!(!copied_imprint.is_created());
        assert_eq!(
            placed.world.get::<Imprint>(imprint_root),
            Some(&Imprint { stamp }),
            "the copy is still an imprint"
        );
        let barrel = entity(
            &placed.world,
            PersistentId::within(copied_imprint, turret.barrel),
        );
        assert_eq!(parent(&placed.world, barrel), Some(imprint_root));
        assert_eq!(
            translation(&placed.world, barrel),
            Vec3::new(3.0, 1.0, 0.0),
            "the override comes along"
        );
    }
}
