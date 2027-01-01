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

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::trust::{FileGuard, Refusals, Trust};
use khora_sdk::Runtime;
use khora_telemetry::MetricsRegistry;

/// A project of its own in the temporary folder, removed when dropped.
pub struct Scratch(PathBuf);

impl Scratch {
    /// Makes an empty project, `tag` in its folder's name.
    pub fn new(tag: &str) -> Self {
        let name = format!(
            "khora-sdk-{tag}-{}-{}",
            std::process::id(),
            AssetUUID::new()
        );
        let scratch = Self(std::env::temp_dir().join(name));
        std::fs::create_dir_all(scratch.assets()).expect("a scratch project");
        scratch
    }

    /// Makes a project holding `files`, by path under `assets/`.
    pub fn with(tag: &str, files: &[(&str, impl AsRef<[u8]>)]) -> Self {
        let scratch = Self::new(tag);
        for (path, bytes) in files {
            scratch.write(path, bytes);
        }
        scratch
    }

    /// Makes a project holding `modules`, by path under `assets/scripts/`.
    pub fn with_scripts(tag: &str, modules: &[(&str, &str)]) -> Self {
        let scratch = Self::new(tag);
        std::fs::create_dir_all(scratch.assets().join("scripts")).expect("the scripts' folder");
        for (module, source) in modules {
            scratch.write_script(module, source);
        }
        scratch
    }

    /// Writes `bytes` at `path` under `assets/`.
    pub fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let file = self.assets().join(path);
        let folder = file.parent().expect("an asset has a folder");
        std::fs::create_dir_all(folder).expect("the asset's folder");
        std::fs::write(file, bytes).expect("the asset is written");
    }

    /// Writes `source` as the script `module`, as an author's editor saves it.
    pub fn write_script(&self, module: &str, source: &str) {
        self.write(&format!("scripts/{module}"), source);
    }

    /// Returns the project's root, which holds `assets/`.
    pub fn root(&self) -> &Path {
        &self.0
    }

    /// Returns the folder of the project's assets, which holds `scripts/`.
    pub fn assets(&self) -> PathBuf {
        self.0.join("assets")
    }

    /// Opens the asset service a launcher opens over the project.
    pub fn service(&self) -> Arc<Mutex<AssetService>> {
        let guard = FileGuard::new(&self.0, Trust::Project, Refusals::detached());
        let ids = AssetIdRegistry::load_or_unread(&guard);
        let metrics = Arc::new(MetricsRegistry::new());
        let service = AssetService::open_loose_files(&self.0, &ids, metrics);
        Arc::new(Mutex::new(service.expect("the project opens")))
    }

    /// Returns a runtime reading the project's assets.
    pub fn runtime(&self) -> Runtime {
        let mut runtime = Runtime::new();
        runtime.services.insert(self.service());
        runtime
    }

    /// Returns a runtime with the project's scripts mounted, as a launcher mounts them before the boot.
    pub fn mounted(&self) -> Runtime {
        let mut runtime = Runtime::new();
        khora_sdk::scripts::install(&mut runtime);
        khora_sdk::scripts::mount(&runtime, &self.assets());
        runtime
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
