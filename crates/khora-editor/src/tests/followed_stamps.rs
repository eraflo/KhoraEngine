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

//! The engine's side of live imprints, played by hand for the editor's tests:
//! a runtime over an open project, and the frames in which the imprints of a
//! world follow its stamps' files.

use std::sync::{Arc, Mutex};

use khora_sdk::khora_core::event::Channel;
use khora_sdk::khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_sdk::khora_core::problems::Problems;
use khora_sdk::khora_data::ecs::{DataSystemRegistration, SystemContext, Tick};
use khora_sdk::khora_data::scene::{FollowRequest, StampCatalog, StampLibrary, StampRevisions};
use khora_sdk::khora_data::AssetStore;
use khora_sdk::{AssetService, GameWorld, Runtime};

use super::scene_loads;
use crate::play_stamps::PlayStamps;
use crate::project_vfs::ProjectVfs;

/// Frames enough for a changed file to be heard and followed, twice over.
const SETTLE_FRAMES: usize = 12;

/// Returns the runtime of an engine whose editor opened `vfs`: it serves the
/// project's assets, and holds the revisions its stamps are read through.
pub(crate) fn runtime_over(vfs: &Arc<Mutex<ProjectVfs>>) -> Runtime {
    let mut runtime = scene_loads::runtime();
    let revisions = runtime
        .resources
        .get::<Arc<StampRevisions>>()
        .cloned()
        .expect("the scene loads hold the revisions the imprints are laid from");
    let shared = Arc::new(Mutex::new(AssetService::empty()));
    vfs.lock().expect("the project").share_assets(&shared);
    runtime.services.insert(shared);
    runtime.resources.insert(AssetStore::new());
    runtime.resources.insert(Arc::new(Problems::default()));
    let play = Arc::new(PlayStamps::default());
    play.follow(Some(vfs), &StampCatalog::new(), &revisions);
    runtime.resources.insert(StampLibrary(play));
    runtime
}

/// Announces that the project's stamps changed, as its watch does after a write.
pub(crate) fn hear_writes(vfs: &Mutex<ProjectVfs>) {
    let project = vfs.lock().expect("the project");
    let mut assets = project.assets();
    for stamp in khora_sdk::stamp_catalog(&assets) {
        assets.invalidate(&stamp);
    }
}

/// Plays frames until the imprints of `world` followed what was announced.
pub(crate) fn settle(runtime: &Runtime, world: &mut GameWorld) {
    for _ in 0..SETTLE_FRAMES {
        frame(runtime, world);
    }
}

/// Plays one frame: a stamp's file is heard of in one, its follow filed and prepared in
/// the next, and landed in the one after.
pub(crate) fn frame(runtime: &Runtime, world: &mut GameWorld) {
    scene_loads::boundary(runtime, world);
    run("imprint_follow", runtime, world);
    run("asset_reload", runtime, world);
    scene_loads::background(runtime);
    prepare_follows(runtime);
    world.inner_world_mut().release_unspent();
}

/// Runs the registered data system `name` once.
fn run(name: &str, runtime: &Runtime, world: &mut GameWorld) {
    let system = khora_sdk::inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is not registered"));
    let ctx = SystemContext {
        since: Tick(0),
        resumed: false,
        scope: None,
    };
    let deck = &mut OutputDeck::new();
    (system.run)(world.inner_world_mut(), runtime, deck, ctx);
}

/// One run of the `loading` family over the follows filed.
fn prepare_follows(runtime: &Runtime) {
    let requests = (runtime.resources.get::<Channel<FollowRequest>>())
        .expect("the runtime holds the follow requests");
    let mut staging = Staging::new();
    for request in requests.drain() {
        let prepared = request.prepare();
        let lease = prepared.lease();
        staging.stage_while(vec![prepared], lease);
    }
    (runtime.resources.get::<Reserve>())
        .expect("the runtime holds the reserve")
        .receive(staging);
}
