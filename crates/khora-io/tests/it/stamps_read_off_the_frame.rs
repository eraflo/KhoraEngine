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

//! Stamps read off the frame: a [`ReaderStamps`] reads a project's
//! `.kstamp` files through the asset service's shared reader, on any
//! thread, without the service's lock. A scene's imprints expand
//! through it on a worker exactly as they do through the service.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::scene::SerializationGoal;
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::{
    capture_subtree, capture_world, collapse, expand, lay_stamp, write_scene_file, CompactEncoding,
    SceneRecord, StampSource,
};
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_io::serialization::{AssetStamps, ReaderStamps, SerializationService};
use khora_telemetry::MetricsRegistry;

/// A stamp of a root named `name` and one child.
fn stamp(name: &str) -> SceneRecord {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new(name)));
    let child = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
        Name::new(format!("{name} barrel")),
    ));
    assert!(world.set_parent(child, Some(root)));
    for entity in [root, child] {
        world.mark_authored(entity).expect("authored");
    }
    capture_subtree(&world, root).expect("the stamp captures")
}

/// A project on disk.
struct Project {
    _root: tempfile::TempDir,
    assets: PathBuf,
}

impl Project {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("a temporary project");
        let assets = root.path().join("assets");
        std::fs::create_dir_all(&assets).expect("the asset folder");
        Self {
            _root: root,
            assets,
        }
    }

    /// Writes `record` as the scene file at `relative` under the asset
    /// folder.
    fn write(&self, relative: &str, record: &SceneRecord) {
        let path = self.assets.join(relative);
        let file = write_scene_file(record, &CompactEncoding).expect("the record writes");
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, file.to_bytes()).expect("the file is written");
    }

    /// The asset service over the project as it is on disk now.
    fn open(&self) -> AssetService {
        let project: &Path = self.assets.parent().expect("the project root");
        AssetService::open_loose_files(
            project,
            &AssetIdRegistry::load_or_unread(&khora_io::trust::FileGuard::new(
                project,
                khora_io::trust::Trust::Project,
                khora_io::trust::Refusals::detached(),
            )),
            Arc::new(MetricsRegistry::new()),
        )
        .expect("the project opens")
    }
}

/// The turret stamp's id.
fn turret() -> AssetUUID {
    AssetUUID::new_v5("stamps/turret.kstamp")
}

/// A project holding the turret stamp and a level scene, and the turret's
/// record as written.
fn project() -> (Project, SceneRecord) {
    let project = Project::new();
    let turret = stamp("Turret");
    project.write("stamps/turret.kstamp", &turret);
    project.write("scenes/level.kscene", &stamp("Level"));
    (project, turret)
}

/// A level holding two turret imprints, the second's barrel moved, as a
/// record linking to the stamp.
fn level(stamps: &dyn StampSource) -> SceneRecord {
    let mut world = World::new();
    let floor = world.spawn((Transform::identity(), Name::new("Floor")));
    world.mark_authored(floor).expect("authored");
    let first = lay_stamp(&mut world, turret(), stamps).expect("the turret comes in");
    let second = lay_stamp(&mut world, turret(), stamps).expect("the turret comes in");
    world.set_parent(first, Some(floor));
    world
        .get_mut::<Transform>(second)
        .expect("placed")
        .translation
        .x = 4.0;
    let record =
        collapse(&capture_world(&world).expect("captures"), stamps).expect("the imprints collapse");
    assert_eq!(record.imprints.len(), 2, "the level links to its turrets");
    record
}

/// **A stamp reader shares across threads**: it is `Send + Sync`, so it is
/// a serialization service's stamp source, and a load through it works.
#[test]
fn a_stamp_reader_is_a_shared_stamp_source() {
    fn shareable<T: Send + Sync + 'static>() {}
    shareable::<ReaderStamps>();

    let (project, _) = project();
    let service = project.open();
    let reader = ReaderStamps::new(service.reader());
    let assets = Arc::new(Mutex::new(service));
    let record = level(&AssetStamps::new(Arc::clone(&assets)));
    let file = write_scene_file(&record, &CompactEncoding).expect("writes");

    let serialization = SerializationService::with_stamps(Arc::new(reader));
    let mut world = World::new();
    serialization
        .load_world(&file, &mut world)
        .expect("the level loads through the reader");
    let saved = serialization
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("saves");
    assert!(!saved.payload.is_empty());
}

/// **A stamp read through the shared reader is the one the service
/// gives.**
#[test]
fn a_stamp_reader_reads_the_stamp_the_service_reads() {
    let (project, written) = project();
    let service = project.open();
    let reader = ReaderStamps::new(service.reader());
    let through_service = AssetStamps::new(Arc::new(Mutex::new(service)));

    let read = reader.stamp(turret()).expect("the turret reads");
    assert_eq!(read, through_service.stamp(turret()).expect("reads"));
    assert_eq!(read, written);
}

/// **A scene's imprints expand on a worker as they do on the frame**: the
/// same record, stamp by stamp, as through the service.
#[test]
fn a_stamp_reader_expands_a_scene_on_a_worker_as_the_service_does() {
    let (project, _) = project();
    let service = project.open();
    let reader = ReaderStamps::new(service.reader());
    let through_service = AssetStamps::new(Arc::new(Mutex::new(service)));
    let record = level(&through_service);
    let expected = expand(&record, &through_service).expect("expands through the service");

    let expanded = std::thread::scope(|scope| {
        scope
            .spawn(|| expand(&record, &reader))
            .join()
            .expect("the worker panicked")
    })
    .expect("expands through the reader");

    assert_eq!(expanded, expected);
}

/// **The reader holds no lock of the service's**: it reads on a worker
/// while the service's lock is held on the frame's thread.
#[test]
fn a_stamp_reader_reads_while_the_service_is_locked() {
    let (project, written) = project();
    let assets = Arc::new(Mutex::new(project.open()));
    let reader = ReaderStamps::new(assets.lock().expect("the service").reader());

    let held = assets.lock().expect("the service");
    let read = std::thread::scope(|scope| {
        scope
            .spawn(|| reader.stamp(turret()))
            .join()
            .expect("the worker panicked")
    });
    drop(held);
    assert_eq!(read, Ok(written));
}

/// **The reader keeps no copy**: a stamp whose file changed is read as it
/// is now.
#[test]
fn a_stamp_reader_reads_the_file_as_it_is_now() {
    let (project, written) = project();
    let reader = ReaderStamps::new(project.open().reader());
    assert_eq!(reader.stamp(turret()), Ok(written));

    let cannon = stamp("Cannon");
    project.write("stamps/turret.kstamp", &cannon);

    assert_eq!(reader.stamp(turret()), Ok(cannon));
}

/// **What is not a stamp is refused**: a scene asset, an id no file has.
#[test]
fn a_stamp_reader_refuses_what_is_not_a_stamp() {
    let (project, _) = project();
    let reader = ReaderStamps::new(project.open().reader());

    assert!(
        reader
            .stamp(AssetUUID::new_v5("scenes/level.kscene"))
            .is_err(),
        "a scene was read as a stamp"
    );
    assert!(reader.stamp(AssetUUID::new()).is_err(), "an unknown id");
}
