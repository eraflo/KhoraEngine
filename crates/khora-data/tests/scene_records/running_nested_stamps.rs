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

//! Running imprints of stamps holding stamps, and of stamps whose file is gone for a while.

use khora_core::asset::AssetUUID;
use khora_core::script::ScriptValue;
use khora_data::ecs::Name;
use khora_data::scene::{capture_subtree, collapse, copy_subtree, expand, lay_stamp};

use super::declared_components::{attach, field_of, with_fields};
use super::running_stamps::Project;
use super::stamp_sample::*;
use super::*;

/// `turret`'s record with its sight renamed.
fn with_a_new_sight(turret: &Turret) -> SceneRecord {
    let (record, ()) = edited(&turret.record, |stamp| {
        let sight = entity(stamp, turret.sight);
        stamp.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".to_owned();
    });
    record
}

/// The outer stamp's file names the part all along: it aims at it again once it is back.
#[test]
fn a_part_lost_and_regained_is_the_one_the_outer_stamp_names() {
    let turret = turret();
    let [inner, outer] = [AssetUUID::new(), AssetUUID::new()];
    let mut project = Project::default();
    project.write(inner, turret.record.clone());
    let tower = tower(inner, &project.files.now());
    let sight = PersistentId::within(tower.turret_root, turret.sight);
    let aiming = {
        let mut world = open(&tower.record, &project.files.now());
        let root = entity(&world, tower.record.entities[0]);
        let aim = ScriptValue::Entity(entity(&world, sight));
        attach(&mut world, root, TURRET, with_fields(&[("aim", aim)]));
        let captured = capture_subtree(&world, root).expect("captures");
        collapse(&captured, &project.files.now()).expect("collapses")
    };
    project.write(outer, aiming);
    let imprint = project.lay(outer);
    let scene = save(&project.world, &project.stamps());
    let nested = PersistentId::within(imprint, tower.turret_root);
    let aimed_at = |world: &World| {
        let target = field_of(world, entity(world, imprint), TURRET, "aim");
        (
            target,
            ScriptValue::Entity(entity(world, PersistentId::within(nested, turret.sight))),
        )
    };
    let (aim, sight) = aimed_at(&project.world);
    assert_eq!(aim, Some(sight));

    let (without, ()) = edited(&turret.record, |stamp| {
        let sight = entity(stamp, turret.sight);
        assert_eq!(stamp.despawn_subtree(sight), 1);
    });
    project.write(inner, without);
    project.follow();
    project.write(inner, turret.record.clone());
    project.follow();

    let (aim, sight) = aimed_at(&open(&scene, &project.files.now()));
    assert_eq!(aim, Some(sight), "as the scene opens");
    let (aim, sight) = aimed_at(&project.world);
    assert_eq!(aim, Some(sight));
}

/// A project reopened on a scene saved while the tower's file was gone, which is back.
///
/// The scene holds the tower whole, the turret inside it and one beside it as links.
struct Reopened {
    project: Project,
    turret: Turret,
    /// The turret's stamp.
    inner: AssetUUID,
    /// The identity of the turret inside the tower, and of the one beside it.
    turrets: [PersistentId; 2],
    tower: PersistentId,
    /// The id of the turret's root in the tower's stamp.
    slot: PersistentId,
}

impl Reopened {
    fn new() -> Self {
        let turret = turret();
        let [inner, outer] = [AssetUUID::new(), AssetUUID::new()];
        let without = Library::default().with(inner, turret.record.clone());
        let tower = tower(inner, &without);
        let files = without.clone().with(outer, tower.record.clone());
        let mut world = World::new();
        let [root, beside] = [outer, inner].map(|stamp| {
            let root = lay_stamp(&mut world, stamp, &files).expect("lays");
            id(&world, root)
        });
        let scene = save(&world, &without);
        assert_eq!(scene.imprints.len(), 2, "both turrets are links");

        let mut project = Project::default();
        project.write(inner, turret.record.clone());
        project.write(outer, tower.record.clone());
        let expanded = expand(&scene, &project.stamps()).expect("expands");
        apply(&mut project.world, &expanded, Identity::Keep).expect("loads");
        Self {
            project,
            turret,
            inner,
            turrets: [PersistentId::within(root, tower.turret_root), beside],
            tower: root,
            slot: tower.turret_root,
        }
    }
}

/// No revision is held of the tower's stamp, which names the one that changed.
#[test]
fn an_imprint_laid_from_no_held_revision_keeps_no_other_from_following() {
    let mut reopened = Reopened::new();
    let project = &mut reopened.project;

    project.write(reopened.inner, with_a_new_sight(&reopened.turret));
    let outcome = project.follow();

    assert_eq!(outcome.refused, []);
    assert_eq!(outcome.followed, [reopened.inner]);
    let sight = project.part(reopened.turrets[1], reopened.turret.sight);
    assert_eq!(name(&project.world, sight), "Sight Mk2");
}

/// The turret is a link, the tower is not: it is a part of the tower still.
#[test]
fn a_linked_imprint_in_one_written_whole_keeps_its_member() {
    let reopened = Reopened::new();
    let world = &reopened.project.world;

    let nested = entity(world, reopened.turrets[0]);

    let member = Member {
        root: entity(world, reopened.tower),
        slot: reopened.slot,
    };
    assert_eq!(world.get::<Member>(nested), Some(&member));
}

/// Each part of the copy stands on the held revision, as the imprint copied does.
#[test]
fn an_imprint_copied_while_its_file_is_gone_follows_once_it_is_back() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let mut project = Project::default();
    project.write(stamp, turret.record.clone());
    let imprint = project.lay(stamp);
    project.lose_every_file();
    let stamps = project.stamps();
    let root = entity(&project.world, imprint);
    let (copy, _) = copy_subtree(&mut project.world, root, &stamps).expect("copies");

    project.write(stamp, with_a_new_sight(&turret));
    let outcome = project.follow();

    assert_eq!(outcome.followed, [stamp]);
    let children = project.world.get::<Children>(copy).expect("two").0.clone();
    let names: Vec<String> = children
        .iter()
        .map(|child| name(&project.world, *child))
        .collect();
    assert_eq!(names, ["Barrel", "Sight Mk2"]);
}
