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

//! The store is the service's cache: a decoded value lands in the store the
//! service holds and nowhere else, a kind is requested by its name, a failure
//! is kept per kind, and a store given to a service serves only what it decoded.

use std::sync::MutexGuard;

use khora_core::asset::font::Font;
use khora_core::asset::{kinds, NamedAsset};
use khora_core::lane::Reserve;
use khora_core::renderer::api::gpu_scene::{create_cube, Mesh};
use khora_core::renderer::api::resource::CpuTexture;
use khora_core::Runtime;
use khora_data::assets::ArrivalsRead;
use tempfile::TempDir;

use super::*;
use crate::asset::{install_decoding, FileLoader, MeshDispatcher, RequestState, Requested};
use crate::systems::asset_intake::take_in_decoded;
use crate::systems::asset_intake::tests::decode_filed;

const CUBE: &str = "meshes/cube.obj";
const TRIANGLE_OBJ: &[u8] = b"v 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nf 1 2 3\n";
const ALBEDO: &str = "textures/albedo.png";
const BODY_FONT: &str = "fonts/body.ttf";
/// A TrueType file starts with `00 01 00 00`; the font decoder keeps the bytes as they are.
const FONT_BYTES: &[u8] = b"\0\x01\0\0font file bytes";
/// The reader the tests follow the mesh store's arrivals as.
const READER: &str = "store_as_cache_tests";

/// Returns the uuid the index gives the file at `rel`.
fn uuid_of(rel: &str) -> AssetUUID {
    AssetUUID::new_v5(rel)
}

/// Returns a real PNG of `width` x `height`, encoded in memory.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let img = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 100, 50, 255]));
    image::DynamicImage::ImageRgba8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encode png");
    bytes
}

/// Writes `files` under `root`, each at its relative path.
fn write_files(root: &Path, files: &[(&str, Vec<u8>)]) {
    for (rel, bytes) in files {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("a parent folder")).expect("the folders");
        fs::write(path, bytes).expect("the file is written");
    }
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

/// Names what a request answered, for assertions.
fn answer<A: Stored>(requested: &Requested<A>) -> &'static str {
    match requested {
        Requested::Ready(_) => "Ready",
        Requested::Pending => "Pending",
        Requested::Failed => "Failed",
    }
}

/// A project's files served by a service wired as the engine wires it: the
/// engine's store, the reserve the `loading` family stages into, the decode hub.
struct Engine {
    _dir: TempDir,
    service: Arc<Mutex<AssetService>>,
    store: AssetStore,
    runtime: Runtime,
}

impl Engine {
    fn new(files: &[(&str, Vec<u8>)]) -> Self {
        let dir = tempdir().expect("a temporary project");
        write_files(dir.path(), files);
        let service = Arc::new(Mutex::new(service_over(dir.path())));
        let store = AssetStore::new();
        let mut runtime = Runtime::default();
        runtime.resources.insert(store.clone());
        runtime.resources.insert(Reserve::new());
        runtime.services.insert(Arc::clone(&service));
        install_decoding(&mut runtime);
        Self {
            _dir: dir,
            service,
            store,
            runtime,
        }
    }

    fn svc(&self) -> MutexGuard<'_, AssetService> {
        self.service.lock().expect("the service's lock")
    }

    /// Decodes what was filed, as the `loading` family does, and takes it in
    /// at the boundary; returns how many decodes it took.
    fn frame(&self) -> usize {
        let decoded = decode_filed(&self.runtime);
        take_in_decoded(&self.runtime);
        decoded
    }
}

/// A decoded value lands in the engine's store, and the service answers from
/// that store alone: a copy removed from the store is not ready.
#[test]
fn a_decoded_value_lands_in_the_store_once() {
    let engine = Engine::new(&[(CUBE, TRIANGLE_OBJ.to_vec())]);
    let cube = uuid_of(CUBE);
    assert_eq!(answer(&engine.svc().request::<Mesh>(&cube)), "Pending");
    assert_eq!(engine.frame(), 1, "one decode filed and taken in");

    let stored = engine
        .store
        .store::<Mesh>()
        .read()
        .unwrap()
        .get(&cube)
        .cloned()
        .expect("the decoded mesh lands in the engine's store");
    match engine.svc().request::<Mesh>(&cube) {
        Requested::Ready(handle) => assert!(handle == stored, "the store's copy is served"),
        other => panic!("a landed mesh is ready, not {}", answer(&other)),
    }

    engine.store.store::<Mesh>().write().unwrap().remove(&cube);
    assert_eq!(
        answer(&engine.svc().request::<Mesh>(&cube)),
        "Pending",
        "with the store's copy gone, the service holds no copy of its own"
    );
}

/// A value named only by its kind is decoded and lands in the store, with no
/// typed request for its type made first.
#[test]
fn a_value_of_a_kind_known_by_name_is_requested() {
    let engine = Engine::new(&[(BODY_FONT, FONT_BYTES.to_vec())]);
    let font = NamedAsset {
        uuid: uuid_of(BODY_FONT),
        kind: kinds::FONT,
    };

    assert_eq!(engine.svc().request_named(font), RequestState::Pending);
    assert_eq!(engine.frame(), 1, "one decode filed and taken in");

    assert!(
        engine
            .store
            .store::<Font>()
            .read()
            .unwrap()
            .contains(&font.uuid),
        "the font lands in the store"
    );
    assert_eq!(engine.svc().request_named(font), RequestState::Ready);
}

/// A kind whose values have no type cannot be requested by name: it answers
/// `Failed` and files no decode.
#[test]
fn a_kind_with_no_value_type_is_failed_by_name() {
    let engine = Engine::new(&[]);
    let scene = NamedAsset {
        uuid: uuid_of("scenes/main.kscene"),
        kind: kinds::SCENE,
    };

    assert_eq!(engine.svc().request_named(scene), RequestState::Failed);
    assert!(
        engine.svc().decode_requests().drain().is_empty(),
        "no decode filed"
    );
}

/// A uuid whose decode failed as one type is still requested, decoded and
/// served as another type.
#[test]
fn a_failure_is_kept_per_kind() {
    let engine = Engine::new(&[(ALBEDO, png(2, 2))]);
    let albedo = uuid_of(ALBEDO);

    assert_eq!(answer(&engine.svc().request::<Mesh>(&albedo)), "Pending");
    engine.frame();
    assert_eq!(
        answer(&engine.svc().request::<Mesh>(&albedo)),
        "Failed",
        "an image does not decode as a mesh"
    );
    assert!(engine.svc().has_failed(&albedo), "failed as some type");

    assert_eq!(
        answer(&engine.svc().request::<CpuTexture>(&albedo)),
        "Pending",
        "failed as a mesh is not failed as a texture"
    );
    assert_eq!(engine.frame(), 1, "the texture's decode is filed");
    assert_eq!(
        answer(&engine.svc().request::<CpuTexture>(&albedo)),
        "Ready"
    );
}

/// Invalidating an asset leaves the store's copy in place, with no `Gone`
/// arrival, while its new value is decoded again.
#[test]
fn an_invalidated_asset_keeps_its_store_copy() {
    let engine = Engine::new(&[(CUBE, TRIANGLE_OBJ.to_vec())]);
    let cube = uuid_of(CUBE);
    engine.svc().request::<Mesh>(&cube);
    engine.frame();

    let mut svc = engine.svc();
    let meshes = svc.store().store::<Mesh>();
    let before = meshes
        .read()
        .unwrap()
        .get(&cube)
        .cloned()
        .expect("the mesh landed in the service's store");
    // Moves this reader's cursor past the landing.
    let _ = meshes.read().unwrap().arrivals(READER);

    svc.invalidate(&cube);

    assert!(
        meshes
            .read()
            .unwrap()
            .get(&cube)
            .is_some_and(|copy| *copy == before),
        "the last good copy stays in the store"
    );
    assert_eq!(
        meshes.read().unwrap().arrivals(READER),
        ArrivalsRead::Since(Vec::new()),
        "no arrival: the copy did not go"
    );
    assert_eq!(answer(&svc.request::<Mesh>(&cube)), "Pending");
    let filed = svc.decode_requests().drain();
    assert!(
        filed
            .iter()
            .any(|request| request.uuid == cube && request.type_id == TypeId::of::<Mesh>()),
        "its decode is filed again: {filed:?}"
    );
}

/// A store given to a service, already holding a copy the service did not
/// decode, does not make that copy ready: it is decoded afresh.
#[test]
fn a_service_given_the_engine_store_serves_nothing_it_did_not_decode() {
    let dir = tempdir().expect("a temporary project");
    write_files(dir.path(), &[(CUBE, TRIANGLE_OBJ.to_vec())]);
    let cube = uuid_of(CUBE);
    let mut svc = service_over(dir.path());
    let engine_store = AssetStore::new();
    engine_store
        .store::<Mesh>()
        .write()
        .unwrap()
        .insert(cube, AssetHandle::new(create_cube(1.0)));

    svc.use_store(engine_store);

    assert_eq!(
        answer(&svc.request::<Mesh>(&cube)),
        "Pending",
        "the foreign copy is not served"
    );
    let filed = svc.decode_requests().drain();
    assert!(
        filed.iter().any(|request| request.uuid == cube),
        "decoded afresh: {filed:?}"
    );
}

/// Giving a service the store it decodes into already keeps what it decoded ready.
#[test]
fn a_service_given_its_own_store_again_keeps_what_it_decoded() {
    let engine = Engine::new(&[(CUBE, TRIANGLE_OBJ.to_vec())]);
    let cube = uuid_of(CUBE);
    engine.svc().request::<Mesh>(&cube);
    engine.frame();

    let mut svc = engine.svc();
    let own = svc.store().clone();
    svc.use_store(own);

    assert_eq!(answer(&svc.request::<Mesh>(&cube)), "Ready");
}

/// A service taking over from another decodes into the store the outgoing one held.
#[test]
fn a_store_swapped_with_the_service_follows_it() {
    let engine_store = AssetStore::new();
    let mut outgoing = AssetService::empty();
    outgoing.use_store(engine_store.clone());
    let mut incoming = AssetService::empty();
    assert!(
        !incoming.store().is_same(&engine_store),
        "a new service decodes into a store of its own"
    );

    incoming.adopt_decode_requests(&mut outgoing);

    assert!(
        incoming.store().is_same(&engine_store),
        "the incoming service decodes into the outgoing one's store"
    );
}

/// The cached count is the copies this service decoded whose files did not change since.
#[test]
fn the_cached_count_is_the_copies_this_service_decoded() {
    let engine = Engine::new(&[
        (CUBE, TRIANGLE_OBJ.to_vec()),
        (BODY_FONT, FONT_BYTES.to_vec()),
    ]);
    let cube = uuid_of(CUBE);
    engine.svc().request::<Mesh>(&cube);
    engine.svc().request::<Font>(&uuid_of(BODY_FONT));
    assert_eq!(engine.frame(), 2);
    assert_eq!(engine.svc().cached_count(), 2);

    engine.svc().invalidate(&cube);

    assert_eq!(
        engine.svc().cached_count(),
        1,
        "the changed mesh is not counted"
    );
}
