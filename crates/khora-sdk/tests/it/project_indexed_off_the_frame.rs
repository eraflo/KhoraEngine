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

//! **A project is indexed off the frame and lands a few frames later, end to
//! end.** The engine boots the `loading` family and its index hub; a host
//! files the open of a project, the family's lane indexes it at the
//! background, and the boundary swaps the new asset service into the
//! engine's. Its assets then resolve through the engine.
//!
//! An index spans frames, so this test waits a bounded number of frames for
//! it, never assumes the frame that files it.

use std::sync::{Arc, Mutex};

use crate::rig::{boot, frame, resource, until, until_some, App, Scratch};
use khora_io::asset::{AssetService, Requested};
use khora_sdk::khora_core::asset::{AssetUUID, IndexKind};
use khora_sdk::khora_core::renderer::api::gpu_scene::Mesh;
use khora_sdk::IndexHub;

/// One triangle.
const TRIANGLE_OBJ: &str = "v 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nf 1 2 3\n";

const MESH: &str = "meshes/hero.obj";

/// **The engine installs the index hub**, and a project opened through it
/// lands off the frame. The engine serves an empty project; after boot its
/// runtime holds the `IndexHub`. The open of another project is filed: its
/// ticket lands `Ok` within a bounded number of frames, the engine's own
/// asset service now indexes that project's mesh, and the mesh then
/// resolves — decoded off the frame through the service that moved in.
#[test]
fn the_engine_installs_the_index_hub() {
    let empty = Scratch::new("indexed-empty");
    let opened = Scratch::with("indexed-opened", &[(MESH, TRIANGLE_OBJ)]);
    let runtime = empty.runtime();
    let assets = runtime.services.get::<Arc<Mutex<AssetService>>>().cloned();
    let assets = assets.expect("the runtime reads the empty project");
    let mut engine = boot(App::idle(), runtime);
    frame(&mut engine);

    let hub = resource::<Arc<IndexHub>>(engine.runtime());
    let ticket = hub.file(opened.root(), IndexKind::Open);
    let outcome = until_some(&mut engine, "the index to land", |_| {
        hub.take_outcome(ticket)
    });

    assert_eq!(outcome, Ok(()), "the open lands");
    let served = engine
        .runtime()
        .services
        .get::<Arc<Mutex<AssetService>>>()
        .cloned()
        .expect("the engine holds an asset service");
    assert!(
        Arc::ptr_eq(&served, &assets),
        "the open moved into the engine's own service"
    );
    let mesh = AssetUUID::new_v5(MESH);
    assert!(
        served
            .lock()
            .expect("the service's lock")
            .index()
            .get_metadata(&mesh)
            .is_some(),
        "the opened project's mesh is indexed"
    );
    until(&mut engine, "the opened project's mesh to resolve", |_| {
        let mut service = served.lock().expect("the service's lock");
        match service.request::<Mesh>(&mesh) {
            Requested::Ready(_) => true,
            Requested::Failed => panic!("the opened project's mesh failed to decode"),
            Requested::Pending => false,
        }
    });
}
