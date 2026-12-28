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

//! A stamp's file edited while a world runs: its imprints gain and lose what it does,
//! and stand as the scene they were saved in would open beside the new file.

use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::script::ScriptValue;
use khora_data::ecs::{Light, Name, Transform};
use khora_data::scene::{
    capture_subtree, lay_stamp, FollowOutcome, LaidStamps, StampRevisions, StampSource,
};

use super::declared_components::{field_of, set_field};
use super::edits_over_domains::assert_came_back;
use super::stamp_sample::*;
use super::*;

/// The project's stamp files, which an author edits while the world runs.
#[derive(Default)]
pub(super) struct Files(Mutex<Library>);

impl Files {
    /// Every file as it stands.
    pub(super) fn now(&self) -> Library {
        self.0.lock().expect("no reader panicked").clone()
    }
}

impl StampSource for Files {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.now().stamp(id)
    }
}

/// A world running over its project's stamp files, read as it was laid from them.
#[derive(Default)]
pub(super) struct Project {
    pub(super) world: World,
    pub(super) files: Arc<Files>,
    pub(super) revisions: Arc<StampRevisions>,
}

impl Project {
    /// What the world's stamps are read through.
    pub(super) fn stamps(&self) -> LaidStamps {
        LaidStamps {
            source: self.files.clone(),
            revisions: self.revisions.clone(),
        }
    }

    /// Writes `record` as the file of `stamp`, and says so.
    pub(super) fn write(&self, stamp: AssetUUID, record: SceneRecord) {
        let mut files = self.files.0.lock().expect("no reader panicked");
        *files = files.clone().with(stamp, record);
        drop(files);
        self.revisions.note_changed([stamp]);
    }

    /// Makes `stamp`'s file one that does not read.
    pub(super) fn lose_every_file(&self) {
        *self.files.0.lock().expect("no reader panicked") = Library::default();
    }

    /// Lays `stamp`, and returns the identity of the imprint's root.
    pub(super) fn lay(&mut self, stamp: AssetUUID) -> PersistentId {
        let stamps = self.stamps();
        let root = lay_stamp(&mut self.world, stamp, &stamps)
            .unwrap_or_else(|e| panic!("the stamp is not laid: {e}"));
        id(&self.world, root)
    }

    /// Follows every stamp whose file changed.
    pub(super) fn follow(&mut self) -> FollowOutcome {
        self.revisions
            .file_follow(&self.world, self.files.clone())
            .expect("a follow is asked for")
            .prepare()
            .commit(&mut self.world)
    }

    /// The entity of the imprint `root` its stamp calls `part`.
    pub(super) fn part(&self, root: PersistentId, part: PersistentId) -> EntityId {
        entity(&self.world, PersistentId::within(root, part))
    }
}

/// A project with a turret laid twice, the first one's barrel pushed aside.
struct Guarded {
    project: Project,
    turret: Turret,
    stamp: AssetUUID,
    imprints: [PersistentId; 2],
}

impl Guarded {
    fn new() -> Self {
        let turret = turret();
        let stamp = AssetUUID::new();
        let mut project = Project::default();
        project.write(stamp, turret.record.clone());
        let imprints = [project.lay(stamp), project.lay(stamp)];
        let barrel = project.part(imprints[0], turret.barrel);
        project
            .world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation = Vec3::new(3.0, 1.0, 0.0);
        Self {
            project,
            turret,
            stamp,
            imprints,
        }
    }

    /// Edits the stamp's file, and asserts the world follows to what its scene,
    /// saved before the edit, opens as beside the new file; each entity it had is the same.
    fn follow_an_edit<T>(&mut self, edit: impl FnOnce(&mut World, &Turret) -> T) -> T {
        let project = &mut self.project;
        let scene = save(&project.world, &project.stamps());
        let before: Vec<(PersistentId, EntityId)> = project
            .world
            .iter_entities()
            .map(|entity| (id(&project.world, entity), entity))
            .collect();
        let file = &self.turret.record;
        let (newer, made) = edited(file, |stamp| edit(stamp, &self.turret));

        project.write(self.stamp, newer);
        let outcome = project.follow();

        assert_eq!(outcome.followed, [self.stamp]);
        assert_eq!(outcome.refused, []);
        let opened = open(&scene, &project.files.now());
        assert_came_back(&opened, &project.world, "followed, against opened");
        for (id, entity) in before {
            if let Some(now) = project.world.entity_with_id(id) {
                assert_eq!(now, entity, "{id:?} became another entity");
            }
        }
        made
    }

    /// The names of the children of the imprint `n`'s root, in order.
    fn children(&self, n: usize) -> Vec<String> {
        let world = &self.project.world;
        let root = entity(world, self.imprints[n]);
        let children = world.get::<Children>(root).expect("it has children");
        children.0.iter().map(|child| name(world, *child)).collect()
    }
}

/// The turret aims at the scope it gained, in each imprint its own.
#[test]
fn a_stamp_that_gains_a_member_gives_it_to_its_imprints() {
    let mut guarded = Guarded::new();

    let scope = guarded.follow_an_edit(|stamp, turret| {
        let root = entity(stamp, turret.root);
        let scope = stamp.spawn((Transform::identity(), Name::new("Scope")));
        assert!(stamp.set_parent(scope, Some(root)));
        set_field(stamp, root, TURRET, "aim", ScriptValue::Entity(scope));
        stamp.mark_authored(scope).expect("authored")
    });

    for (n, imprint) in guarded.imprints.into_iter().enumerate() {
        let project = &guarded.project;
        let scope = project.part(imprint, scope);
        assert_eq!(guarded.children(n), ["Barrel", "Sight", "Scope"]);
        assert_eq!(
            field_of(
                &project.world,
                entity(&project.world, imprint),
                TURRET,
                "aim"
            ),
            Some(ScriptValue::Entity(scope))
        );
    }
    let barrel = guarded
        .project
        .part(guarded.imprints[0], guarded.turret.barrel);
    assert_eq!(
        translation(&guarded.project.world, barrel),
        Vec3::new(3.0, 1.0, 0.0),
        "the scene's own value"
    );
}

/// The barrel the scene pushed aside goes as well: the stamp's removal wins.
#[test]
fn a_stamp_that_loses_a_member_takes_it_from_its_imprints() {
    let mut guarded = Guarded::new();
    let barrels = guarded
        .imprints
        .map(|imprint| guarded.project.part(imprint, guarded.turret.barrel));

    guarded.follow_an_edit(|stamp, turret| {
        let barrel = entity(stamp, turret.barrel);
        assert_eq!(stamp.despawn_subtree(barrel), 1);
    });

    for (n, barrel) in barrels.into_iter().enumerate() {
        assert!(!guarded.project.world.contains(barrel));
        assert_eq!(guarded.children(n), ["Sight"]);
    }
}

#[test]
fn a_stamp_that_loses_or_gains_a_component_does_so_in_its_imprints() {
    let mut guarded = Guarded::new();

    guarded.follow_an_edit(|stamp, turret| {
        let (root, sight) = (entity(stamp, turret.root), entity(stamp, turret.sight));
        stamp.remove_component::<Light>(root).expect("lit");
        stamp.add_component(sight, Light::point()).expect("unlit");
    });

    for imprint in guarded.imprints {
        let project = &guarded.project;
        let root = entity(&project.world, imprint);
        let sight = project.part(imprint, guarded.turret.sight);
        assert!(project.world.get::<Light>(root).is_none());
        assert!(project.world.get::<Light>(sight).is_some());
    }
}

#[test]
fn a_stamp_that_reorders_its_children_reorders_its_imprints() {
    let mut guarded = Guarded::new();
    assert_eq!(guarded.children(0), ["Barrel", "Sight"]);

    guarded.follow_an_edit(|stamp, turret| {
        let (root, barrel) = (entity(stamp, turret.root), entity(stamp, turret.barrel));
        assert!(stamp.set_parent(barrel, Some(root)), "it goes last");
    });

    for n in 0..2 {
        assert_eq!(guarded.children(n), ["Sight", "Barrel"]);
    }
}

/// A turret nested in a tower follows the turret's file, under the raise the tower gave it.
#[test]
fn a_nested_imprint_follows_the_inner_stamp() {
    let turret = turret();
    let (inner, outer) = (AssetUUID::new(), AssetUUID::new());
    let mut project = Project::default();
    project.write(inner, turret.record.clone());
    let tower = tower(inner, &project.files.now());
    project.write(outer, tower.record.clone());
    let imprint = project.lay(outer);
    let nested = PersistentId::within(imprint, tower.turret_root);
    let barrel = project.part(nested, turret.barrel);

    let (newer, ()) = edited(&turret.record, |stamp| {
        let barrel = entity(stamp, turret.barrel);
        stamp.get_mut::<Name>(barrel).expect("named").0 = "Barrel Mk2".to_owned();
        let root = entity(stamp, turret.root);
        stamp
            .get_mut::<Transform>(root)
            .expect("placed")
            .translation = Vec3::new(1.0, 0.0, 0.0);
    });
    project.write(inner, newer);
    let outcome = project.follow();

    assert_eq!(outcome.followed, [inner]);
    assert_eq!(name(&project.world, barrel), "Barrel Mk2");
    assert_eq!(
        translation(&project.world, entity(&project.world, nested)),
        Vec3::new(0.0, 5.0, 0.0),
        "the tower's own"
    );
    let subtree = capture_subtree(&project.world, entity(&project.world, imprint));
    assert_eq!(subtree.expect("captures").entities.len(), 4);
}
