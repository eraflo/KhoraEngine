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

//! The stamps a game in play spawns from: the open project's, read through
//! its VFS and kept decoded by its asset service.
//!
//! Installed in the runtime when the editor starts, before any project is
//! open: the project is followed, not captured.

use std::sync::{Arc, Mutex, TryLockError};

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_core::sync::LockExt;
use khora_sdk::khora_data::scene::{SceneRecord, StampCatalog, StampRevisions, StampSource};

use crate::project_vfs::ProjectVfs;

/// The open project's stamps, or none before one opens.
///
/// Each as the scene's imprints were laid from it, whatever its file holds since.
#[derive(Default)]
pub struct PlayStamps(Mutex<Option<Followed>>);

impl PlayStamps {
    /// Follows `open`, the project open now, and keeps `catalog` to its stamps.
    ///
    /// It does so however the project was opened; nothing changes while it
    /// stays the one followed. Its stamps are read through `revisions`, which
    /// then hold none of the project followed before.
    pub fn follow(
        &self,
        open: Option<&Arc<Mutex<ProjectVfs>>>,
        catalog: &StampCatalog,
        revisions: &Arc<StampRevisions>,
    ) {
        let mut followed = self.0.lock_recovered();
        let same = match (followed.as_ref(), open) {
            (Some(followed), Some(open)) => Arc::ptr_eq(&followed.project, open),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        *followed = open.map(|open| Followed {
            project: Arc::clone(open),
            revisions: Arc::clone(revisions),
        });
        match open {
            Some(open) => open
                .lock_recovered()
                .follow_stamps(catalog.clone(), Arc::clone(revisions)),
            None => {
                catalog.replace(std::iter::empty());
                revisions.clear();
            }
        }
    }

    fn followed(&self) -> Result<Followed, String> {
        let followed = self.0.lock_recovered().clone();
        followed.ok_or_else(|| "no project is open".to_owned())
    }
}

impl StampSource for PlayStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let followed = self.followed()?;
        followed.revisions.as_laid(id, || {
            // Tried, not waited for: the frame boundary must never stall on — or,
            // on its own thread, deadlock against — an editor action holding the
            // project. A spawn refused here is logged, and nothing is made.
            let source = match followed.project.try_lock() {
                Ok(project) => project.stamps().source,
                Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner().stamps().source,
                Err(TryLockError::WouldBlock) => {
                    let busy = "the project is busy: the editor is reading or writing it";
                    return Err(busy.to_owned());
                }
            };
            source.stamp_now(id)
        })
    }

    /// Read off the frame: it waits for the project.
    fn stamp_now(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let source = self.followed()?.project.lock_recovered().stamps().source;
        source.stamp_now(id)
    }
}

/// The project followed, and the revisions its stamps are read through.
#[derive(Clone)]
struct Followed {
    project: Arc<Mutex<ProjectVfs>>,
    revisions: Arc<StampRevisions>,
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use khora_sdk::khora_data::ecs::World;
    use khora_sdk::khora_data::scene::{
        capture_subtree, write_scene_file, CompactEncoding, StampCatalog, StampRevisions,
        StampSource,
    };
    use khora_sdk::prelude::ecs::*;
    use khora_sdk::MetricsRegistry;

    use super::PlayStamps;
    use crate::project_stamps::ProjectStamps;
    use crate::project_vfs::ProjectVfs;

    /// A project on disk holding one stamp, removed when dropped.
    struct Project {
        root: PathBuf,
        vfs: Arc<Mutex<ProjectVfs>>,
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn project(name: &str) -> Project {
        let mut world = World::new();
        let root = world.spawn((Transform::identity(), Name::new(name)));
        world.mark_authored(root).expect("authored");
        let record = capture_subtree(&world, root).expect("the stamp captures");
        let dir = std::env::temp_dir().join(format!(
            "khora-editor-play-stamps-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).expect("the asset folder");
        let file = write_scene_file(&record, &CompactEncoding).expect("the stamp writes");
        std::fs::write(assets.join(format!("{name}.kstamp")), file.to_bytes())
            .expect("the stamp is written");
        let vfs = ProjectVfs::open(dir.clone(), Arc::new(MetricsRegistry::new()))
            .expect("the project opens");
        Project {
            root: dir,
            vfs: Arc::new(Mutex::new(vfs)),
        }
    }

    fn only_stamp(catalog: &StampCatalog) -> khora_sdk::khora_core::asset::AssetUUID {
        let held = catalog.snapshot();
        assert_eq!(held.len(), 1, "one stamp: {held:?}");
        *held.iter().next().expect("one")
    }

    #[test]
    fn the_project_opened_next_is_the_one_whose_stamps_spawn() {
        let (first, second) = (project("Crate"), project("Barrel"));
        let (stamps, catalog) = (PlayStamps::default(), StampCatalog::new());
        let revisions = Arc::new(StampRevisions::new());

        stamps.follow(Some(&first.vfs), &catalog, &revisions);
        let crate_stamp = only_stamp(&catalog);
        assert!(stamps.stamp(crate_stamp).is_ok());

        stamps.follow(Some(&second.vfs), &catalog, &revisions);
        let barrel = only_stamp(&catalog);
        assert_ne!(barrel, crate_stamp, "the catalog is the second project's");
        assert!(stamps.stamp(barrel).is_ok());
        assert!(
            stamps.stamp(crate_stamp).is_err(),
            "the first project's is gone"
        );
    }

    /// **The same project opened again is a new project to follow.**
    ///
    /// A stamp written to it meanwhile is one the catalog holds and the game
    /// reads, and the catalog follows the new opening's reindexes.
    #[test]
    fn the_same_project_opened_again_is_followed_anew() {
        let first = project("Chest");
        let (stamps, catalog) = (PlayStamps::default(), StampCatalog::new());
        let revisions = Arc::new(StampRevisions::new());
        stamps.follow(Some(&first.vfs), &catalog, &revisions);
        let chest = only_stamp(&catalog);

        let copy = |to: &str| {
            std::fs::copy(
                first.root.join("assets").join("Chest.kstamp"),
                first.root.join("assets").join(format!("{to}.kstamp")),
            )
            .expect("the stamp is copied");
        };
        copy("Coffer");
        let reopened = Arc::new(Mutex::new(
            ProjectVfs::open(first.root.clone(), Arc::new(MetricsRegistry::new()))
                .expect("the project opens again"),
        ));
        stamps.follow(Some(&reopened), &catalog, &revisions);

        let held = catalog.snapshot();
        assert_eq!(held.len(), 2, "the stamp written meanwhile: {held:?}");
        for stamp in held.iter() {
            assert!(stamps.stamp(*stamp).is_ok(), "{stamp} reads");
        }
        assert!(held.contains(&chest));

        copy("Trunk");
        reopened
            .lock()
            .expect("unpoisoned")
            .rebuild_index()
            .expect("the project reindexes");
        assert_eq!(
            catalog.snapshot().len(),
            3,
            "the reopened project's reindex"
        );
    }

    /// **Another project opened leaves no stamp of the one before**: two projects
    /// may give one id to two stamps, and a stamp held would be laid for the other.
    #[test]
    fn another_project_opened_forgets_the_stamps_held_of_the_one_before() {
        let (first, second) = (project("Keg"), project("Urn"));
        let (stamps, catalog) = (PlayStamps::default(), StampCatalog::new());
        let revisions = Arc::new(StampRevisions::new());
        stamps.follow(Some(&first.vfs), &catalog, &revisions);
        let keg = only_stamp(&catalog);
        ProjectStamps(&first.vfs)
            .stamp(keg)
            .expect("the project's stamp reads");
        assert!(revisions.holds(keg), "a stamp read is held");

        stamps.follow(Some(&second.vfs), &catalog, &revisions);
        assert!(!revisions.holds(keg), "the next project holds its stamp");
    }

    #[test]
    fn with_no_project_open_nothing_spawns() {
        let first = project("Lamp");
        let (stamps, catalog) = (PlayStamps::default(), StampCatalog::new());
        let revisions = Arc::new(StampRevisions::new());
        stamps.follow(Some(&first.vfs), &catalog, &revisions);
        let lamp = only_stamp(&catalog);

        stamps.follow(None, &catalog, &revisions);

        assert!(catalog.snapshot().is_empty());
        assert!(stamps.stamp(lamp).is_err());
    }
}
