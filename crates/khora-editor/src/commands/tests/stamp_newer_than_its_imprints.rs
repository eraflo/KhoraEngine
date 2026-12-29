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

//! What the editor does while a stamp's file is newer than the revision its
//! imprints were laid from: an apply, a save, and the former file written back.

use std::path::Path;

use khora_sdk::editor_ui::StampApplyScope;
use khora_sdk::khora_core::ecs::PersistentId;
use khora_sdk::prelude::math::Vec3;
use khora_sdk::MetricsRegistry;

use super::super::*;
use super::stamp_apply::{project, spawn_turrets, transform_mut, translation, LEVEL};
use crate::tests::followed_stamps;

/// **Applying is refused while the stamp's file is newer than the one the
/// imprint was laid from**: writing the whole imprint would put the older values
/// back. Nothing is written, heard of or not; it applies once followed.
#[test]
fn applying_is_refused_while_the_file_is_newer_than_the_imprint() {
    for (heard, name) in [(false, "stamp-apply-unheard"), (true, "stamp-apply-heard")] {
        let project = project(name);
        let mut world = GameWorld::new();
        let turret = spawn_turrets(&project, &mut world, 1).remove(0);
        let barrel = turret.member(&world, project.ids.barrel);
        transform_mut(&mut world, barrel).translation.x = 5.0;
        project.edit_turret_file(|stamp| {
            let sight = stamp.entity_with_id(project.ids.sight).expect("the sight");
            stamp.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
        });
        if heard {
            followed_stamps::hear_writes(&project.vfs);
        }
        let newer = std::fs::read(project.turret_file()).expect("the stamp file reads");

        for scope in [
            StampApplyScope::Imprint,
            StampApplyScope::Component {
                type_name: "Transform".to_owned(),
            },
        ] {
            super::apply_to_stamp(&project.vfs, &world, barrel, scope);
            assert_eq!(
                std::fs::read(project.turret_file()).expect("the stamp file reads"),
                newer,
                "{name}: the newer file was written over"
            );
        }

        followed_stamps::hear_writes(&project.vfs);
        followed_stamps::settle(&project.runtime, &mut world);
        project.apply(&mut world, barrel, StampApplyScope::Imprint);

        let stamp = project.turret_on_disk();
        assert_eq!(
            translation(&stamp, project.ids.barrel),
            Vec3::new(5.0, 1.0, 0.0),
            "{name}: the push is not applied once the file is followed"
        );
        let sight = stamp.entity_with_id(project.ids.sight).expect("the sight");
        let sight = stamp.get::<Name>(sight).map(Name::as_str);
        assert_eq!(sight, Some("Sight Mk2"), "{name}: the edit was undone");
    }
}

/// **The former file written back brings the former imprints back**, the one
/// that was applied keeping its place in the scene.
#[test]
fn the_former_file_written_back_undoes_an_apply_in_the_other_imprints() {
    let project = project("stamp-apply-undone");
    let former = std::fs::read(project.turret_file()).expect("the stamp file reads");
    let mut world = GameWorld::new();
    let turrets = spawn_turrets(&project, &mut world, 2);
    let barrel = turrets[0].member(&world, project.ids.barrel);
    let other = turrets[1].member(&world, project.ids.barrel);
    transform_mut(&mut world, barrel).translation.x = 5.0;
    project.apply(&mut world, barrel, StampApplyScope::Imprint);
    assert_eq!(
        transform_mut(&mut world, other).translation,
        Vec3::new(5.0, 1.0, 0.0)
    );

    std::fs::write(project.turret_file(), former).expect("the former file is written back");
    followed_stamps::hear_writes(&project.vfs);
    followed_stamps::settle(&project.runtime, &mut world);

    assert_eq!(
        transform_mut(&mut world, other).translation,
        Vec3::new(0.0, 1.0, 0.0)
    );
    assert_eq!(project.inspect(&world, other).override_count(), 0);
}

/// **A scene saved beside a newer stamp loses nothing**: its imprints are
/// compared with the revision they were laid from, so what the file changed is
/// no override of theirs, and what they override is kept.
#[test]
fn a_scene_saved_beside_a_newer_stamp_takes_its_edit_when_opened_again() {
    let project = project("scene-beside-a-newer-stamp");
    let mut world = GameWorld::new();
    let turret = spawn_turrets(&project, &mut world, 1).remove(0);
    let barrel = turret.member(&world, project.ids.barrel);
    transform_mut(&mut world, barrel).translation.x = 5.0;
    project.edit_turret_file(|stamp| {
        let sight = stamp.entity_with_id(project.ids.sight).expect("the sight");
        stamp.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".into();
    });

    {
        let mut pvfs = project.vfs.lock().expect("the project");
        assert!(
            crate::scene_io::save_scene_in_project(&mut pvfs, &world, Path::new(LEVEL)),
            "the level saves"
        );
    }

    let mut opened = GameWorld::new();
    let mut pvfs = ProjectVfs::open(project.root.clone(), Arc::new(MetricsRegistry::new()))
        .expect("the project opens again");
    assert!(
        crate::scene_io::load_scene_in_project(&mut pvfs, &mut opened, LEVEL),
        "the level opens"
    );

    let opened = opened.inner_world();
    let sight = opened
        .entity_with_id(PersistentId::within(turret.id, project.ids.sight))
        .expect("the sight");
    let sight = opened.get::<Name>(sight).map(Name::as_str);
    assert_eq!(
        sight,
        Some("Sight Mk2"),
        "the older name was saved as an override"
    );
    assert_eq!(
        translation(opened, PersistentId::within(turret.id, project.ids.barrel)),
        Vec3::new(5.0, 1.0, 0.0),
        "the push the imprint overrides was lost"
    );
}
