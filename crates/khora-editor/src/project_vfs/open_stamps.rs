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

//! The project's stamps: how they are read, and through which revisions.

use std::sync::Arc;

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_data::scene::{
    LaidStamps, SceneRecord, StampCatalog, StampRevisions, StampSource,
};
use khora_sdk::ReaderStamps;

use super::ProjectVfs;

/// The stamps `files` reads, until the revisions held are another project's.
///
/// Two projects may give one id to two stamps: a load of the former one, still
/// being read once the next is open, must hold none of its own there.
pub(super) struct OpenStamps {
    files: ReaderStamps,
    revisions: Arc<StampRevisions>,
    /// The era of the revisions the project is read in.
    era: u64,
}

impl OpenStamps {
    /// Returns the stamps `files` reads, for as long as `revisions` are in `era`.
    pub(super) fn new(files: ReaderStamps, revisions: Arc<StampRevisions>, era: u64) -> Self {
        Self {
            files,
            revisions,
            era,
        }
    }
}

impl StampSource for OpenStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if self.revisions.era() != self.era {
            return Err("its project is not the one open".to_owned());
        }
        self.files.stamp(id)
    }
}

impl ProjectVfs {
    /// Keeps `catalog` to this project's stamps from now on, and reads them through `revisions`.
    pub fn follow_stamps(&mut self, catalog: StampCatalog, revisions: Arc<StampRevisions>) {
        self.read_stamps_through(revisions);
        catalog.replace(khora_sdk::stamp_catalog(&self.assets()));
        self.stamp_catalog = Some(catalog);
    }

    /// Reads this project's stamps through `revisions`, the engine's, from now on.
    ///
    /// They then hold none of the project open before: two projects may give one
    /// id to two stamps. Nothing is done when they are the ones read through.
    pub fn read_stamps_through(&mut self, revisions: Arc<StampRevisions>) {
        if !Arc::ptr_eq(&self.stamp_revisions, &revisions) {
            revisions.clear();
            self.stamp_revisions = revisions;
        }
        self.stamp_era = self.stamp_revisions.era();
    }

    /// Returns this project's stamps, each as the scene's imprints were laid from it.
    pub fn stamps(&self) -> LaidStamps {
        LaidStamps {
            source: Arc::new(OpenStamps::new(
                ReaderStamps::new(self.assets().reader()),
                Arc::clone(&self.stamp_revisions),
                self.stamp_era,
            )),
            revisions: Arc::clone(&self.stamp_revisions),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use khora_sdk::khora_core::asset::AssetUUID;
    use khora_sdk::khora_data::scene::{SceneRecord, StampRevisions, StampSource};
    use khora_sdk::MetricsRegistry;

    use crate::project_vfs::ProjectVfs;

    /// Two projects may give one id to two stamps: the next one starts with none held.
    #[test]
    fn a_project_reads_its_stamps_through_revisions_emptied_of_the_formers() {
        let root = std::env::temp_dir().join(format!("khora-open-stamps-{}", std::process::id()));
        std::fs::create_dir_all(root.join("assets")).expect("the folder");
        let mut vfs = ProjectVfs::open(root.clone(), Arc::new(MetricsRegistry::new()))
            .expect("the project opens");
        let revisions = Arc::new(StampRevisions::new());
        let [former, own] = [AssetUUID::new_v5("former"), AssetUUID::new_v5("own")];
        let hold = |id| revisions.as_laid(id, || Ok(SceneRecord::default()));
        hold(former).expect("held");

        vfs.read_stamps_through(Arc::clone(&revisions));
        assert!(!revisions.holds(former), "the former project's");
        hold(own).expect("held");
        vfs.read_stamps_through(Arc::clone(&revisions));
        assert!(revisions.holds(own), "the same revisions, given again");

        let stamps = vfs.stamps();
        revisions.clear();
        let closed = stamps.stamp_now(own).expect_err("another project is open");
        assert!(closed.contains("not the one open"), "{closed}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
