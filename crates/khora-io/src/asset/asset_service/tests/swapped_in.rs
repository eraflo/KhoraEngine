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

//! A service swapped into the engine's place serves none of the copies the
//! outgoing project left in the engine's store as ready, until it decoded them.

use khora_core::asset::{kinds, AssetDecoding};
use khora_core::lane::{OutputDeck, Reserve};
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::Runtime;
use khora_data::ecs::{DataSystemRegistration, Observer, SystemContext, World};
use tempfile::TempDir;

use super::*;
use crate::asset::{attach_decoding, install_decoding, FileLoader, MeshDispatcher, Requested};
use crate::systems::asset_intake::take_in_decoded;
use crate::systems::asset_intake::tests::decode_filed;

const CUBE: &str = "meshes/cube.obj";
const TRIANGLE_OBJ: &[u8] = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
const QUAD_OBJ: &[u8] = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n";
/// An OBJ the mesh decoder refuses: a vertex that is no number, a face past the vertices.
const BROKEN_OBJ: &[u8] = b"v x y z\nf 1 2 9\n";

/// Returns a project folder holding `bytes` at [`CUBE`].
fn project_with_cube(bytes: &[u8]) -> TempDir {
    let dir = tempdir().expect("a temporary project");
    let path = dir.path().join(CUBE);
    fs::create_dir_all(path.parent().expect("a parent folder")).expect("the folders");
    fs::write(path, bytes).expect("the file is written");
    dir
}

/// Returns a service over the files under `root`, with the inventory decoders and meshes.
fn service_over(root: &Path) -> AssetService {
    let index_bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        root,
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .expect("the project indexes");
    let mut service = AssetService::new(
        &index_bytes,
        Box::new(FileLoader::new(root)),
        Arc::new(MetricsRegistry::new()),
        None,
    )
    .expect("an asset service over the project");
    service.register_inventory_decoders();
    service.register_decoder::<Mesh>(kinds::MESH.name(), MeshDispatcher::default());
    service
}

/// Runs the registered data system `name` once over `world`, as the scheduler's runner does.
fn run_system(runtime: &Runtime, world: &mut World, name: &'static str) {
    let registration = inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is registered"));
    let observer = Observer::DataSystem(name);
    let ctx = SystemContext {
        since: world.observer_last_seen(observer),
        resumed: world.observer_resumes(observer),
        scope: None,
    };
    let tick = world.begin_run();
    (registration.run)(world, runtime, &mut OutputDeck::default(), ctx);
    world.note_observer_run(observer, tick);
    world.end_run();
}

/// A service that decoded an asset in its own project before it was swapped
/// into the engine's place is never served, as ready, the copy the outgoing
/// project left in the engine's store under the same uuid.
///
/// The swap announces that copy as stale, so the reload decodes it again;
/// until it lands, it is pending, not the other project's mesh.
#[test]
fn a_swapped_in_service_never_serves_the_outgoing_projects_copy_meanwhile() {
    let outgoing_project = project_with_cube(QUAD_OBJ);
    let incoming_project = project_with_cube(TRIANGLE_OBJ);
    let cube = AssetUUID::new_v5(CUBE);

    // The engine serves the outgoing project: its quad lands in the engine's store.
    let engine_service = Arc::new(Mutex::new(service_over(outgoing_project.path())));
    let store = AssetStore::new();
    let mut runtime = Runtime::default();
    runtime.resources.insert(store.clone());
    runtime.resources.insert(Reserve::new());
    runtime.services.insert(Arc::clone(&engine_service));
    install_decoding(&mut runtime);
    let _ = engine_service.lock().unwrap().request::<Mesh>(&cube);
    decode_filed(&runtime);
    take_in_decoded(&runtime);
    let outgoing_copy = store
        .store::<Mesh>()
        .read()
        .unwrap()
        .get(&cube)
        .cloned()
        .expect("the outgoing project's quad is in the engine's store");

    // The incoming project's service loaded its own triangle before the swap.
    let mut own = service_over(incoming_project.path());
    own.load::<Mesh>(&cube)
        .expect("the incoming project's triangle loads");

    // Swapped in as the editor's `share_assets` and `asset_index_intake` do.
    {
        let mut target = engine_service.lock().unwrap();
        std::mem::swap(&mut own, &mut *target);
        target.announce_replacing(&own);
        target.adopt_decode_requests(&mut own);
    }
    // The reload sees the announced uuid and files its decode.
    let mut world = World::new();
    run_system(&runtime, &mut world, "asset_reload");

    let answered = engine_service.lock().unwrap().request::<Mesh>(&cube);
    match answered {
        Requested::Ready(handle) => assert!(
            handle != outgoing_copy,
            "the outgoing project's quad ({} positions) is served as the incoming \
             service's ready copy before its own triangle was decoded again",
            handle.positions.len()
        ),
        Requested::Pending => {}
        Requested::Failed => panic!("the incoming triangle decodes"),
    };
}

/// A service swapped into the engine's place, whose asset it loaded from a
/// file broken since, never keeps, as its last good copy, the one the outgoing
/// project left in the engine's store.
///
/// That copy is another project's: the reload drops it rather than serving it
/// as ready until the file changes again.
#[test]
fn a_swapped_in_service_never_keeps_the_outgoing_projects_copy_as_its_last_good_one() {
    let outgoing_project = project_with_cube(QUAD_OBJ);
    let incoming_project = project_with_cube(TRIANGLE_OBJ);
    let cube = AssetUUID::new_v5(CUBE);

    let engine_service = Arc::new(Mutex::new(service_over(outgoing_project.path())));
    let store = AssetStore::new();
    let mut runtime = Runtime::default();
    runtime.resources.insert(store.clone());
    runtime.resources.insert(Reserve::new());
    runtime.services.insert(Arc::clone(&engine_service));
    install_decoding(&mut runtime);
    let _ = engine_service.lock().unwrap().request::<Mesh>(&cube);
    decode_filed(&runtime);
    take_in_decoded(&runtime);
    let outgoing_copy = store
        .store::<Mesh>()
        .read()
        .unwrap()
        .get(&cube)
        .cloned()
        .expect("the outgoing project's quad is in the engine's store");

    // The incoming project's triangle loaded, then its file was broken.
    let mut own = service_over(incoming_project.path());
    own.load::<Mesh>(&cube)
        .expect("the incoming project's triangle loads");
    fs::write(incoming_project.path().join(CUBE), BROKEN_OBJ).expect("the file is written");

    {
        let mut target = engine_service.lock().unwrap();
        std::mem::swap(&mut own, &mut *target);
        target.announce_replacing(&own);
        target.adopt_decode_requests(&mut own);
    }
    let mut world = World::new();
    for _ in 0..4 {
        take_in_decoded(&runtime);
        run_system(&runtime, &mut world, "asset_reload");
        decode_filed(&runtime);
    }

    let answered = engine_service.lock().unwrap().request::<Mesh>(&cube);
    if let Requested::Ready(handle) = answered {
        assert!(
            handle != outgoing_copy,
            "the outgoing project's quad ({} positions) is kept as the incoming service's \
             last good copy",
            handle.positions.len()
        );
    }
}

/// The engine's copy of an asset is another project's until this service
/// decodes that asset; from then on it is this service's last good copy.
#[test]
fn a_replaced_services_copy_is_kept_only_once_this_service_decoded_the_asset() {
    let mut outgoing = shared_service(shared_files());
    outgoing.load::<TestNote>(&note()).expect("the note loads");
    let mut incoming = shared_service(shared_files());
    incoming.announce_replacing(&outgoing);
    incoming.adopt_decode_requests(&mut outgoing);

    assert!(!incoming.keep_held(note(), note_type()));
    incoming.serve_meanwhile(note(), note_type());
    assert!(
        matches!(incoming.request::<TestNote>(&note()), Requested::Pending),
        "the outgoing project's note is not served"
    );

    incoming.load::<TestNote>(&note()).expect("the note loads");
    incoming.invalidate(&note());
    incoming.serve_meanwhile(note(), note_type());
    assert!(
        matches!(incoming.request::<TestNote>(&note()), Requested::Ready(_)),
        "its own note is served while it is decoded again"
    );
    assert!(incoming.keep_held(note(), note_type()));
}

/// The decode was asked of the replaced service, and would be taken in by the
/// one in its place. The former had seen many changes, the latter none.
#[test]
fn a_decode_filed_by_a_replaced_service_is_turned_down_once_another_is_attached() {
    let former = Arc::new(Mutex::new(shared_service(shared_files())));
    let mut runtime = Runtime::default();
    runtime.services.insert(Arc::clone(&former));
    install_decoding(&mut runtime);
    let filed = {
        let mut former = former.lock().unwrap();
        for _ in 0..8 {
            former.invalidate(&later());
        }
        let _ = former.request::<TestNote>(&note());
        former.decode_requests().drain()
    };
    assert_eq!(filed.len(), 1, "the premise: the note is asked for");
    let attached = Arc::new(Mutex::new(shared_service(shared_files())));
    runtime.services.insert(Arc::clone(&attached));

    attach_decoding(&runtime);

    // Asked before the lease, whose refusal asks for a reconcile of its own.
    assert!(
        attached.lock().unwrap().take_reconcile(),
        "what the references name is asked of the service attached"
    );
    let decoding = runtime.resources.get::<Arc<dyn AssetDecoding>>().unwrap();
    let (_, lease) = decoding.decode_leased(&filed[0]);
    let lease = lease.expect("a decode of a service is leased");
    assert!(!lease.holds(), "it was asked of the replaced service");
}
