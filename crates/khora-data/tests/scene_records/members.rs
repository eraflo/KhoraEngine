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

//! What ties an entity to its imprint: laid with it, kept by moves, saves and
//! copies, taken off when the imprint is detached.

use khora_core::asset::AssetUUID;
use khora_data::ecs::{Imprint, Member, Name, Transform};
use khora_data::scene::{
    capture_subtree, copy_subtree, detach_imprint, imprint_of, instantiate_subtree, lay_stamp,
    lay_stamp_at, serialize_subtree, ImprintOf,
};

use super::snapshot::{load_snapshot, snapshot_of};
use super::stamp_sample::*;
use super::*;

/// A tower holding a turret, laid under a level of the scene.
struct Laid {
    world: World,
    library: Library,
    turret: Turret,
    tower: Tower,
    turret_stamp: AssetUUID,
    tower_stamp: AssetUUID,
    level: EntityId,
    /// The identity of the tower's root.
    imprint: PersistentId,
}

fn laid() -> Laid {
    let turret = turret();
    let (turret_stamp, tower_stamp) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default().with(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &library);
    let library = library.with(tower_stamp, tower.record.clone());
    let mut world = World::new();
    let level = world.spawn((Transform::identity(), Name::new("Level")));
    world.mark_authored(level).expect("authored");
    let root = lay_stamp(&mut world, tower_stamp, &library).expect("lays");
    assert!(world.set_parent(root, Some(level)));
    Laid {
        imprint: id(&world, root),
        world,
        library,
        turret,
        tower,
        turret_stamp,
        tower_stamp,
        level,
    }
}

impl Laid {
    /// The roots of the tower and of the turret inside, and the turret's barrel, in `world`.
    fn entities(&self, world: &World) -> [EntityId; 3] {
        let nested = PersistentId::within(self.imprint, self.tower.turret_root);
        let barrel = PersistentId::within(nested, self.turret.barrel);
        [self.imprint, nested, barrel].map(|id| entity(world, id))
    }

    /// Asserts `world` holds the imprint, each part a member of the innermost one.
    #[track_caller]
    fn assert_whole(&self, world: &World, case: &str) {
        self.assert_whole_at(world, self.entities(world), case);
    }

    #[track_caller]
    fn assert_whole_at(&self, world: &World, [root, nested, barrel]: [EntityId; 3], case: &str) {
        assert_eq!(world.get::<Member>(root), None, "{case}: the outermost");
        let stamp = self.tower_stamp;
        assert_eq!(world.get(root), Some(&Imprint { stamp }), "{case}");
        let held = Member {
            root,
            slot: self.tower.turret_root,
        };
        assert_eq!(world.get(nested), Some(&held), "{case}: a nested root");
        let stamp = self.turret_stamp;
        assert_eq!(world.get(nested), Some(&Imprint { stamp }), "{case}");
        let held = Member {
            root: nested,
            slot: self.turret.barrel,
        };
        assert_eq!(world.get(barrel), Some(&held), "{case}: a part");
        assert_eq!(world.get::<Imprint>(barrel), None, "{case}: a part");
    }
}

/// Whether `record` says of any entity that it is a member.
fn says_members(record: &SceneRecord) -> bool {
    let mut names = record.pages.iter().flat_map(|page| &page.components);
    names.any(|name| name == "Member")
}

#[test]
fn a_member_knows_its_imprint() {
    let laid = laid();
    laid.assert_whole(&laid.world, "laid");
    assert_eq!(laid.world.get::<Member>(laid.level), None);

    let mut world = World::new();
    let root = world.reserver().reserve();
    lay_stamp_at(&mut world, root, laid.tower_stamp, &laid.library).expect("lays");
    let nested = PersistentId::within(id(&world, root), laid.tower.turret_root);
    let barrel = PersistentId::within(nested, laid.turret.barrel);
    let parts = [id(&world, root), nested, barrel].map(|id| entity(&world, id));
    laid.assert_whole_at(&world, parts, "laid in play");
}

/// A scene saves links, from which each part is a member again.
#[test]
fn members_are_left_out_of_a_scene_and_come_back_with_it() {
    let laid = laid();
    let scene = save(&laid.world, &laid.library);
    assert!(!says_members(&scene), "{scene:?}");
    // The scene's own: what the imprint hangs under. Of a value or a member, nothing.
    let mut sheet = scene.imprints[0].sheet.clone();
    let hung = std::mem::take(&mut sheet.added);
    assert_eq!(hung.entities, [laid.imprint]);
    let names: Vec<_> = hung
        .pages
        .iter()
        .flat_map(|page| &page.components)
        .collect();
    assert_eq!(names, ["Parent"]);
    assert!(sheet.is_empty(), "no override: {sheet:?}");
    laid.assert_whole(&open(&scene, &laid.library), "a scene");
}

#[test]
fn members_come_back_with_a_snapshot() {
    let laid = laid();
    let mut world = World::new();
    // Entities of its own, so that no id is the same in both.
    for _ in 0..5 {
        world.spawn(Name::new("already here"));
    }
    load_snapshot(&mut world, &snapshot_of(&laid.world)).expect("loads");
    laid.assert_whole(&world, "a snapshot");
}

/// No stamp to read, no link to write: its parts are still its parts.
#[test]
fn an_imprint_written_whole_keeps_its_members() {
    let laid = laid();
    let scene = save(&laid.world, &Library::default());
    assert_eq!(scene.imprints, []);
    laid.assert_whole(&open(&scene, &Library::default()), "written whole");
}

/// The stamp's author may have saved it from an imprint: its file says nothing
/// of who belongs to the imprints laid from it.
#[test]
fn what_a_stamp_file_says_of_members_is_not_read() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let (record, ()) = edited(&turret.record, |world| {
        let [root, barrel, sight] =
            [turret.root, turret.barrel, turret.sight].map(|id| entity(world, id));
        let elsewhere = Member {
            root: sight,
            slot: PersistentId::authored(7),
        };
        for part in [root, barrel] {
            world.add_component(part, elsewhere).expect("it had none");
        }
    });
    assert!(says_members(&record));
    let mut world = World::new();

    let library = Library::default().with(stamp, record);
    let root = lay_stamp(&mut world, stamp, &library).expect("lays");

    assert_eq!(world.get::<Member>(root), None);
    for slot in [turret.barrel, turret.sight] {
        let part = entity(&world, PersistentId::within(id(&world, root), slot));
        assert_eq!(world.get(part), Some(&Member { root, slot }));
    }
}

/// Moved out of the tree, it is a part of the imprint still, across a save too.
#[test]
fn a_member_hung_elsewhere_stays_a_member() {
    let mut laid = laid();
    let [_, nested, barrel] = laid.entities(&laid.world);
    assert!(laid.world.set_parent(barrel, Some(laid.level)));
    assert!(laid.world.set_parent(nested, None));

    laid.assert_whole(&laid.world, "moved");
    let imprint = ImprintOf {
        root: nested,
        stamp: laid.turret_stamp,
    };
    assert_eq!(imprint_of(&laid.world, barrel), Some(imprint));
    let scene = save(&laid.world, &laid.library);
    assert_eq!(scene.imprints.len(), 1);
    let opened = open(&scene, &laid.library);
    laid.assert_whole(&opened, "opened again");
    assert_same_world(&laid.world, &opened, "opened again");
}

/// Copied within the session or through a file, its parts name the copy.
#[test]
fn a_duplicated_imprint_has_members_of_its_own() {
    let mut laid = laid();
    let [root, ..] = laid.entities(&laid.world);
    let (copied, _) = copy_subtree(&mut laid.world, root, &laid.library).expect("copies");
    let bytes = serialize_subtree(&laid.world, root, &laid.library).expect("writes");
    let read = instantiate_subtree(&mut laid.world, &bytes, &laid.library).expect("reads");

    for (case, copy) in [("copied", copied), ("written and read", read)] {
        assert_ne!(copy, root);
        let nested = PersistentId::within(id(&laid.world, copy), laid.tower.turret_root);
        let barrel = PersistentId::within(nested, laid.turret.barrel);
        let [nested, barrel] = [nested, barrel].map(|id| entity(&laid.world, id));
        laid.assert_whole_at(&laid.world, [copy, nested, barrel], case);
    }
    laid.assert_whole(&laid.world, "the first");
}

/// The copy of a nested root is an outermost one; the copy of a plain part is
/// a plain entity.
#[test]
fn a_copied_part_of_an_imprint_is_no_member() {
    let mut laid = laid();
    let [_, nested, barrel] = laid.entities(&laid.world);
    let (turret, _) = copy_subtree(&mut laid.world, nested, &laid.library).expect("copies");
    let (alone, _) = copy_subtree(&mut laid.world, barrel, &laid.library).expect("copies");
    let bytes = serialize_subtree(&laid.world, barrel, &laid.library).expect("writes");
    let read = instantiate_subtree(&mut laid.world, &bytes, &laid.library).expect("reads");

    let stamp = laid.turret_stamp;
    assert_eq!(laid.world.get(turret), Some(&Imprint { stamp }));
    for copy in [turret, alone, read] {
        assert_eq!(laid.world.get::<Member>(copy), None);
    }
    for copy in [alone, read] {
        assert_eq!(name(&laid.world, copy), "Barrel");
        assert_eq!(imprint_of(&laid.world, copy), None);
    }
}

/// Its root despawned alone, a part is of no imprint, and a scene saves it plain.
#[test]
fn a_member_whose_root_is_gone_belongs_to_no_imprint() {
    let mut laid = laid();
    let [_, nested, barrel] = laid.entities(&laid.world);
    assert!(laid.world.set_parent(barrel, None));
    let barrel_id = id(&laid.world, barrel);
    laid.world.despawn_subtree(nested);
    assert_eq!(imprint_of(&laid.world, barrel), None);

    let mut plain = World::new();
    let part = plain.spawn(Name::new("part"));
    let held = Member {
        root: part,
        slot: laid.turret.barrel,
    };
    let other = plain.spawn((Name::new("other"), held));
    let scene = save(&plain, &laid.library);
    assert!(!says_members(&scene), "its root is no imprint's");
    assert_eq!(imprint_of(&plain, other), None);

    let opened = open(&save(&laid.world, &laid.library), &laid.library);
    assert!(opened.entity_with_id(barrel_id).is_some(), "it is saved");
}

/// Its values stay, its links go; the turret inside is an imprint of the scene's own.
#[test]
fn a_detached_imprint_is_plain_and_the_one_inside_it_its_own() {
    let mut laid = laid();
    let [root, nested, barrel] = laid.entities(&laid.world);
    assert!(laid.world.set_parent(barrel, Some(laid.level)));
    laid.world.get_mut::<Name>(barrel).expect("named").0 = "Bent barrel".to_owned();
    let before = components_of(&laid.world, root);

    assert!(detach_imprint(&mut laid.world, root));

    let mut plain = before;
    assert!(plain.remove("Imprint").is_some());
    assert_eq!(components_of(&laid.world, root), plain);
    assert_eq!(imprint_of(&laid.world, root), None);
    assert_eq!(laid.world.get::<Member>(nested), None);
    let turret = ImprintOf {
        root: nested,
        stamp: laid.turret_stamp,
    };
    for part in [nested, barrel] {
        assert_eq!(imprint_of(&laid.world, part), Some(turret));
    }
    assert_eq!(laid.world.entity_count(), 1 + 4);

    let scene = save(&laid.world, &laid.library);
    let links: Vec<PersistentId> = scene.imprints.iter().map(|link| link.root).collect();
    assert_eq!(links, [id(&laid.world, nested)]);
    assert!(has_row(&scene, laid.imprint), "the tower is plain");
    let opened = open(&scene, &laid.library);
    assert_same_world(&laid.world, &opened, "detached");

    assert!(detach_imprint(&mut laid.world, nested), "it is outermost");
    for part in [nested, barrel] {
        assert_eq!(laid.world.get::<Member>(part), None);
        assert_eq!(imprint_of(&laid.world, part), None);
    }
    let scene = save(&laid.world, &laid.library);
    assert_eq!(scene.imprints, []);
}

/// One inside another is part of it; what is no imprint has nothing to detach.
#[test]
fn only_an_outermost_imprint_is_detached() {
    let mut laid = laid();
    let [_, nested, barrel] = laid.entities(&laid.world);
    let gone = laid.world.spawn(Name::new("gone"));
    laid.world.despawn(gone);
    let before = capture_world(&laid.world).expect("captures");

    for refused in [nested, barrel, laid.level, gone] {
        assert!(!detach_imprint(&mut laid.world, refused), "{refused:?}");
    }

    assert_eq!(capture_world(&laid.world).expect("captures"), before);
    laid.assert_whole(&laid.world, "untouched");
    let subtree = capture_subtree(&laid.world, nested).expect("captures");
    assert_eq!(subtree.entities.len(), 3);
}
