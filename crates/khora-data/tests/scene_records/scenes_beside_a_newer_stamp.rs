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

//! A scene saved while a stamp's file is newer than the imprints it holds.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_data::ecs::{Imprint, Name, Transform};
use khora_data::scene::record::ReportKind;
use khora_data::scene::{collapse_reporting, expand_reporting, StampSource};

use super::running_stamps::Project;
use super::stamp_sample::*;
use super::*;

/// The turret with a scope hung under its root and its sight renamed, and the scope's id.
fn newer(turret: &Turret) -> (SceneRecord, PersistentId) {
    edited(&turret.record, |stamp| {
        let (root, sight) = (entity(stamp, turret.root), entity(stamp, turret.sight));
        stamp.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".to_owned();
        let scope = stamp.spawn((Transform::identity(), Name::new("Scope")));
        assert!(stamp.set_parent(scope, Some(root)));
        stamp.mark_authored(scope).expect("authored")
    })
}

/// The scope the file gained is no part the scene took out, and the sight it
/// renamed is no name the scene chose: opened, the scene has both.
#[test]
fn saving_a_scene_beside_a_newer_stamp_loses_nothing() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let mut project = Project::default();
    project.write(stamp, turret.record.clone());
    let imprint = project.lay(stamp);
    let barrel = project.part(imprint, turret.barrel);
    let aside = Vec3::new(3.0, 1.0, 0.0);
    project
        .world
        .get_mut::<Transform>(barrel)
        .expect("placed")
        .translation = aside;
    let (file, scope) = newer(&turret);
    project.write(stamp, file);

    let scene = save(&project.world, &project.stamps());

    let [link] = scene.imprints.as_slice() else {
        panic!("one link: {:?}", scene.imprints);
    };
    assert_eq!(link.sheet.erased, [], "nothing was taken out");
    assert_eq!(link.sheet.traits.len(), 1, "{:?}", link.sheet.traits);
    let files = project.files.now();
    let (_, report) = expand_reporting(&scene, &files).expect("expands");
    assert_eq!(report, []);
    let opened = open(&scene, &files);
    let part = |part| entity(&opened, PersistentId::within(imprint, part));
    assert_eq!(name(&opened, part(scope)), "Scope");
    assert_eq!(name(&opened, part(turret.sight)), "Sight Mk2");
    assert_eq!(translation(&opened, part(turret.barrel)), aside);
    assert_eq!(opened.iter_entities().count(), 4);
}

/// A link to a file that is gone would open as nothing: the held revision does
/// not hide it.
#[test]
fn an_imprint_whose_stamp_file_is_gone_is_written_whole() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let mut project = Project::default();
    project.write(stamp, turret.record);
    let imprint = project.lay(stamp);
    project.lose_every_file();
    let stamps = project.stamps();
    stamps.stamp(stamp).expect("its revision is held");

    let captured = capture_world(&project.world).expect("captures");
    let (scene, report) = collapse_reporting(&captured, &stamps, &[]).expect("collapses");

    assert_eq!(scene.imprints, []);
    let [entry] = report.as_slice() else {
        panic!("one entry: {report:?}");
    };
    assert_eq!(entry.entity, Some(imprint));
    assert!(matches!(entry.kind, ReportKind::WrittenWhole { .. }));
    let opened = open(&scene, &project.files.now());
    assert_same_world(&project.world, &opened, "written whole");
    let root = entity(&opened, imprint);
    assert_eq!(opened.get::<Imprint>(root), Some(&Imprint { stamp }));
}
