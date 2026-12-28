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

//! The project's stamps, as a load or a save reads them.

use khora_sdk::khora_core::asset::AssetUUID;

use crate::project_vfs::ProjectVfs;

/// The project's stamps, read through its VFS: a stamp is the scene file its asset id names.
///
/// Each as the scene's imprints were laid from it. Locks the VFS to find a stamp, not while it is
/// read, so it can be handed to a load or a save that does not hold it.
pub struct ProjectStamps<'a>(pub &'a std::sync::Mutex<ProjectVfs>);

impl ProjectStamps<'_> {
    fn stamps(&self) -> std::result::Result<khora_sdk::khora_data::scene::LaidStamps, String> {
        let project = self.0.lock();
        let project = project.map_err(|_| "the project VFS is poisoned".to_owned())?;
        Ok(project.stamps())
    }
}

impl khora_sdk::khora_data::scene::StampSource for ProjectStamps<'_> {
    fn stamp(
        &self,
        id: AssetUUID,
    ) -> std::result::Result<khora_sdk::khora_data::scene::SceneRecord, String> {
        self.stamps()?.stamp(id)
    }

    fn stamp_now(
        &self,
        id: AssetUUID,
    ) -> std::result::Result<khora_sdk::khora_data::scene::SceneRecord, String> {
        self.stamps()?.stamp_now(id)
    }
}
