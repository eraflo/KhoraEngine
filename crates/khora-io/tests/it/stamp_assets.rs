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

//! Stamps as assets: a project's `.kstamp` files decoded once by its
//! [`AssetService`] and kept — a bullet spawned every frame reads nothing
//! from the disk — until the hot reload invalidates a changed one. And the
//! project's stamp catalog: the identities of exactly its stamps.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::Runtime;
use khora_data::assets::{AssetEviction, LivenessConfig};
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::{
    capture_subtree, lay_stamp, write_scene_file, CompactEncoding, SceneRecord, StampAsset,
    StampSource,
};
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_io::serialization::{read_stamp, stamp_catalog, AssetStamps};
use khora_telemetry::MetricsRegistry;

/// A one-entity stamp named `name`.
fn named_stamp(name: &str) -> SceneRecord {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new(name)));
    world.mark_authored(root).expect("authored");
    capture_subtree(&world, root).expect("the stamp captures")
}

/// Writes `record` as the scene file at `path`.
fn write_record(path: &Path, record: &SceneRecord) {
    let file = write_scene_file(record, &CompactEncoding).expect("the record writes");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, file.to_bytes()).expect("the file is written");
}

/// A project on disk, and its asset service over it.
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

    /// Writes `record` at `relative` under the asset folder.
    fn write(&self, relative: &str, record: &SceneRecord) {
        write_record(&self.assets.join(relative), record);
    }

    /// The asset service over the project as it is on disk now.
    fn open(&self) -> AssetService {
        let project = self.assets.parent().expect("the project root");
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

/// **A stamp is read from the disk once.** Read again — its file changed,
/// then removed — it is the stamp first read: the service keeps it.
#[test]
fn a_stamp_is_read_from_the_disk_once() {
    let project = Project::new();
    let written = named_stamp("Bullet");
    project.write("stamps/bullet.kstamp", &written);
    let stamps = AssetStamps::new(Arc::new(Mutex::new(project.open())));
    let bullet = AssetUUID::new_v5("stamps/bullet.kstamp");

    let first = stamps.stamp(bullet).expect("the bullet reads");
    assert_eq!(first, written);

    project.write("stamps/bullet.kstamp", &named_stamp("Rocket"));
    assert_eq!(
        stamps.stamp(bullet),
        Ok(first.clone()),
        "a changed file was read again"
    );
    std::fs::remove_file(project.assets.join("stamps/bullet.kstamp")).expect("removed");
    assert_eq!(
        stamps.stamp(bullet),
        Ok(first),
        "a removed file was read again"
    );
}

/// **Invalidating a stamp drops it**: the service held it, and the next
/// read decodes the file as it is now.
#[test]
fn an_invalidated_stamp_is_read_again() {
    let project = Project::new();
    project.write("stamps/bullet.kstamp", &named_stamp("Bullet"));
    let assets = Arc::new(Mutex::new(project.open()));
    let stamps = AssetStamps::new(Arc::clone(&assets));
    let bullet = AssetUUID::new_v5("stamps/bullet.kstamp");
    let first = stamps.stamp(bullet).expect("the bullet reads");

    let rocket = named_stamp("Rocket");
    project.write("stamps/bullet.kstamp", &rocket);
    assert!(
        assets.lock().expect("the service").invalidate(&bullet),
        "the service held the stamp it read"
    );

    let again = stamps.stamp(bullet).expect("the stamp reads again");
    assert_ne!(again, first);
    assert_eq!(again, rocket);
}

/// **An asset that is not a stamp is refused**, and so is an id no file
/// has.
#[test]
fn an_asset_that_is_not_a_stamp_is_refused() {
    let project = Project::new();
    project.write("stamps/bullet.kstamp", &named_stamp("Bullet"));
    project.write("scenes/level.kscene", &named_stamp("Level"));
    let stamps = AssetStamps::new(Arc::new(Mutex::new(project.open())));

    assert!(stamps
        .stamp(AssetUUID::new_v5("stamps/bullet.kstamp"))
        .is_ok());
    assert!(
        stamps
            .stamp(AssetUUID::new_v5("scenes/level.kscene"))
            .is_err(),
        "a scene was read as a stamp"
    );
    assert!(stamps.stamp(AssetUUID::new()).is_err());
}

/// **A stamp freed while its imprints live is read again at its next use.**
///
/// An imprint links to its stamp by id, which names no copy: nothing
/// naming the stamp, its stored copy is freed once it has slept. Read again,
/// it is decoded from its file anew and is the record first read.
#[test]
fn a_freed_stamp_is_read_again_at_its_next_use() {
    let project = Project::new();
    let written = named_stamp("Bullet");
    project.write("stamps/bullet.kstamp", &written);
    let assets = Arc::new(Mutex::new(project.open()));
    let stamps = AssetStamps::new(Arc::clone(&assets));
    let bullet = AssetUUID::new_v5("stamps/bullet.kstamp");
    let mut world = World::new();
    for _ in 0..2 {
        lay_stamp(&mut world, bullet, &stamps).expect("the bullet is placed");
    }
    let store = assets.lock().expect("the service").store().clone();
    let held = || {
        store
            .store::<StampAsset>()
            .read()
            .expect("the stamp store")
            .contains(&bullet)
    };
    assert!(held(), "the premise: the stamp read is held");
    let mut runtime = Runtime::default();
    runtime.resources.insert(store.clone());
    runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 16,
    });
    let mut eviction = AssetEviction::new();

    for _ in 0..3 {
        eviction.tick(&world, &runtime);
    }
    assert!(
        !held(),
        "nothing names the stamp: its copy is freed while its imprints live"
    );

    let loads = assets.lock().expect("the service").load_count();
    assert_eq!(
        read_stamp(&mut assets.lock().expect("the service"), bullet),
        Ok(written),
        "read again, it is the record first read"
    );
    assert_eq!(
        assets.lock().expect("the service").load_count(),
        loads + 1,
        "decoded again from its file"
    );
}

/// **`read_stamp` reads a stamp from a service**, and refuses a scene and
/// an id no file has, each with a message.
#[test]
fn read_stamp_reads_a_stamp_and_refuses_anything_else() {
    let project = Project::new();
    let written = named_stamp("Bullet");
    project.write("stamps/bullet.kstamp", &written);
    project.write("scenes/level.kscene", &named_stamp("Level"));
    let mut assets = project.open();

    assert_eq!(
        read_stamp(&mut assets, AssetUUID::new_v5("stamps/bullet.kstamp")),
        Ok(written)
    );
    assert!(read_stamp(&mut assets, AssetUUID::new_v5("scenes/level.kscene")).is_err());
    assert!(read_stamp(&mut assets, AssetUUID::new()).is_err());
}

/// **The catalog is exactly the project's stamps**: every `.kstamp`, and
/// no scene or other asset.
#[test]
fn the_stamp_catalog_lists_exactly_the_stamps() {
    let project = Project::new();
    project.write("stamps/bullet.kstamp", &named_stamp("Bullet"));
    project.write("stamps/enemies/grunt.kstamp", &named_stamp("Grunt"));
    project.write("scenes/level.kscene", &named_stamp("Level"));
    std::fs::create_dir_all(project.assets.join("textures")).expect("the folder");
    std::fs::write(project.assets.join("textures/stone.png"), b"PNG").expect("a texture");

    let catalog = stamp_catalog(&project.open());

    assert_eq!(
        catalog,
        BTreeSet::from([
            AssetUUID::new_v5("stamps/bullet.kstamp"),
            AssetUUID::new_v5("stamps/enemies/grunt.kstamp"),
        ])
    );
}

/// A project with no stamp has an empty catalog.
#[test]
fn a_project_without_stamps_has_an_empty_catalog() {
    let project = Project::new();
    project.write("scenes/level.kscene", &named_stamp("Level"));

    assert!(stamp_catalog(&project.open()).is_empty());
}
