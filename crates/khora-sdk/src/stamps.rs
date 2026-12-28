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

//! The stamps a running game spawns from: where the frame boundary reads
//! them, and the catalog a script's `Spawn` is checked against in its turn.

use std::sync::{Arc, Mutex};

use khora_core::Runtime;
use khora_data::scene::{LaidStamps, StampCatalog, StampLibrary, StampRevisions};
use khora_io::asset::AssetService;
use khora_io::serialization::{stamp_catalog, AssetStamps};

/// Returns the stamps `assets` holds, each as the running world's imprints were laid from it.
///
/// Read through the revisions `runtime` holds, the ones the scene loads read through.
pub(crate) fn laid(runtime: &Runtime, assets: &Arc<Mutex<AssetService>>) -> Arc<LaidStamps> {
    let revisions = runtime.resources.get::<Arc<StampRevisions>>();
    Arc::new(LaidStamps {
        source: Arc::new(AssetStamps::new(Arc::clone(assets))),
        revisions: revisions.cloned().unwrap_or_default(),
    })
}

/// Makes the stamps `assets` holds the ones a running game's scripts spawn.
///
/// Installs the library the frame boundary reads and the catalog a script's
/// `Spawn` is checked against, keeping either the runtime already has, and
/// fills the catalog from the same asset index.
pub fn install(runtime: &mut Runtime, assets: Arc<Mutex<AssetService>>) {
    if runtime.resources.get::<StampLibrary>().is_none() {
        let library = StampLibrary(laid(runtime, &assets));
        runtime.resources.insert(library);
    }
    let resources = &mut runtime.resources;
    if resources.get::<StampCatalog>().is_none() {
        resources.insert(StampCatalog::new());
    }
    if let Some(catalog) = runtime.resources.get::<StampCatalog>() {
        fill(catalog, &assets);
    }
}

/// Fills the stamp catalog again from the runtime's asset service.
///
/// Call it after the project's assets were indexed anew, so a stamp added
/// since can be spawned.
pub fn refresh(runtime: &Runtime) {
    if let (Some(catalog), Some(assets)) = (
        runtime.resources.get::<StampCatalog>(),
        runtime.services.get::<Arc<Mutex<AssetService>>>(),
    ) {
        fill(catalog, assets);
    }
}

/// Replaces `catalog`'s stamps with those `assets` indexes; logs a poisoned service.
fn fill(catalog: &StampCatalog, assets: &Mutex<AssetService>) {
    match assets.lock() {
        Ok(assets) => catalog.replace(stamp_catalog(&assets)),
        Err(_) => {
            log::error!("the asset service is poisoned: the stamp catalog was not refreshed")
        }
    }
}
