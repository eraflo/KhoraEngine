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
//! is kept per kind until its own file changes, a store given to a service
//! serves only what it decoded, a copy freed from the store is forgotten, and
//! a shed one is read again under its generation unless its file changed.

use std::sync::MutexGuard;

use khora_core::asset::font::Font;
use khora_core::asset::{kinds, NamedAsset};
use khora_core::lane::Reserve;
use khora_core::renderer::api::gpu_scene::{create_cube, Mesh};
use khora_core::renderer::api::resource::CpuTexture;
use khora_core::Runtime;
use khora_data::assets::{ArrivalKind, ArrivalsRead};
use tempfile::TempDir;

use super::*;
use crate::asset::{install_decoding, FileLoader, MeshDispatcher, RequestState, Requested};
use crate::systems::asset_intake::take_in_decoded;
use crate::systems::asset_intake::tests::decode_filed;

const CUBE: &str = "meshes/cube.obj";
const TRIANGLE_OBJ: &[u8] = b"v 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nf 1 2 3\n";
const ALBEDO: &str = "textures/albedo.png";
const BODY_FONT: &str = "fonts/body.ttf";
/// A `.kmat` that holds no material.
const BROKEN_MATERIAL: &str = "materials/broken.kmat";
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

/// A glTF holding one triangle whose positions sit in the buffer file `uri`
/// beside it: the glTF's JSON and the buffer's bytes.
fn triangle_gltf(uri: &str) -> (Vec<u8>, Vec<u8>) {
    let corners: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let bin: Vec<u8> = corners
        .iter()
        .flatten()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let json = format!(
        r#"{{
            "asset": {{ "version": "2.0" }},
            "buffers": [ {{ "uri": "{uri}", "byteLength": {len} }} ],
            "bufferViews": [ {{ "buffer": 0, "byteOffset": 0, "byteLength": {len} }} ],
            "accessors": [ {{
                "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]
            }} ],
            "meshes": [ {{ "primitives": [ {{ "attributes": {{ "POSITION": 0 }} }} ] }} ],
            "nodes": [ {{ "mesh": 0 }} ],
            "scenes": [ {{ "nodes": [0] }} ],
            "scene": 0
        }}"#,
        len = bin.len()
    );
    (json.into_bytes(), bin)
}

/// Removes the copy of `kind` the store holds under `uuid`, as the eviction frees it.
fn free(store: &AssetStore, kind: khora_core::asset::AssetKind, uuid: AssetUUID) {
    let binding =
        khora_data::assets::AssetValueRegistration::of_kind(kind).expect("the kind is bound");
    (binding.remove)(store, uuid);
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
    let font = NamedAsset::asset(uuid_of(BODY_FONT), kinds::FONT);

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
    let scene = NamedAsset::asset(uuid_of("scenes/main.kscene"), kinds::SCENE);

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

/// A copy freed from the store is forgotten by the service at the next
/// boundary: it counts it neither served nor current. Named again, it is
/// decoded from its file and lands.
#[test]
fn a_freed_asset_is_forgotten_by_the_service() {
    let engine = Engine::new(&[(CUBE, TRIANGLE_OBJ.to_vec())]);
    let cube = uuid_of(CUBE);
    let key = (cube, TypeId::of::<Mesh>());
    engine.svc().request::<Mesh>(&cube);
    assert_eq!(engine.frame(), 1, "the premise: the mesh is decoded");
    {
        let svc = engine.svc();
        assert!(
            svc.served.contains(&cube) && svc.current.contains(&key),
            "the premise: the service served it and holds it current"
        );
    }

    let meshes =
        khora_data::assets::AssetValueRegistration::of_kind(kinds::MESH).expect("a mesh is bound");
    (meshes.remove)(&engine.store, cube);
    assert_eq!(engine.frame(), 0, "nothing was filed");

    {
        let svc = engine.svc();
        assert!(!svc.served.contains(&cube), "the freed mesh is not served");
        assert!(!svc.current.contains(&key), "nor current");
    }
    let mesh = NamedAsset::asset(cube, kinds::MESH);
    assert_eq!(engine.svc().request_named(mesh), RequestState::Pending);
    assert_eq!(
        engine.frame(),
        1,
        "named again, it is decoded from its file"
    );
    assert!(
        engine.store.store::<Mesh>().read().unwrap().contains(&cube),
        "and lands in the store"
    );
    assert_eq!(engine.svc().request_named(mesh), RequestState::Ready);
}

/// A material that failed to decode is not decoded again when another
/// file changes: one decode, and so one warning, in all.
#[test]
fn an_invalidation_retries_only_what_it_touches() {
    let engine = Engine::new(&[
        (BROKEN_MATERIAL, b"not a material".to_vec()),
        (CUBE, TRIANGLE_OBJ.to_vec()),
    ]);
    let broken = NamedAsset::asset(uuid_of(BROKEN_MATERIAL), kinds::MATERIAL);
    assert_eq!(engine.svc().request_named(broken), RequestState::Pending);
    assert_eq!(engine.frame(), 1, "the premise: its decode is filed once");
    assert_eq!(
        engine.svc().request_named(broken),
        RequestState::Failed,
        "the premise: it failed"
    );

    engine.svc().invalidate(&uuid_of(CUBE));

    assert_eq!(
        engine.svc().request_named(broken),
        RequestState::Failed,
        "a change to another file leaves the failure as it was"
    );
    assert_eq!(engine.frame(), 0, "not decoded again");
    assert!(engine.svc().has_failed(&broken.uuid));
}

/// A material that failed to decode is decoded again once its own file changes.
#[test]
fn an_invalidated_broken_asset_is_retried() {
    let engine = Engine::new(&[(BROKEN_MATERIAL, b"not a material".to_vec())]);
    let broken = NamedAsset::asset(uuid_of(BROKEN_MATERIAL), kinds::MATERIAL);
    engine.svc().request_named(broken);
    assert_eq!(engine.frame(), 1);
    assert_eq!(
        engine.svc().request_named(broken),
        RequestState::Failed,
        "the premise: it failed"
    );

    engine.svc().invalidate(&broken.uuid);

    assert!(
        !engine.svc().has_failed(&broken.uuid),
        "its failure is forgotten"
    );
    assert_eq!(engine.svc().request_named(broken), RequestState::Pending);
    assert_eq!(engine.frame(), 1, "its decode is filed again");
}

/// A container opened to read its parts is closed once every part it served
/// is freed from the store; while one part is still held, it stays open.
#[test]
fn a_container_is_closed_with_its_last_freed_part() {
    let (gltf, bin) = triangle_gltf("tri.bin");
    let engine = Engine::new(&[("models/tri.gltf", gltf), ("models/tri.bin", bin)]);
    engine.svc().register_default_decoders(engine._dir.path());
    let file = uuid_of("models/tri.gltf");
    let mesh = AssetUUID::sub_asset(file, "mesh0/prim0");
    let scene = AssetUUID::sub_asset(file, "scene");
    assert!(
        engine.svc().load::<Mesh>(&mesh).is_ok(),
        "the mesh part loads"
    );
    assert!(
        engine
            .svc()
            .load::<khora_data::scene::PrefabAsset>(&scene)
            .is_ok(),
        "the scene part loads"
    );
    assert!(
        engine.svc().containers.opened(&file).is_some(),
        "the premise: the glTF is open"
    );

    free(&engine.store, kinds::MESH, mesh);
    engine.frame();
    assert!(
        engine.svc().containers.opened(&file).is_some(),
        "the scene part is still held: the glTF stays open"
    );

    free(&engine.store, kinds::PREFAB, scene);
    engine.frame();
    assert!(
        !engine.svc().containers.opened(&file).is_some(),
        "its last part freed, the glTF is closed"
    );
}

/// Loads the glTF at `models/tri.gltf` whole and its mesh part into a new
/// engine; returns the engine, the glTF and the part.
fn whole_and_part_loaded() -> (Engine, AssetUUID, AssetUUID) {
    let (gltf, bin) = triangle_gltf("tri.bin");
    let engine = Engine::new(&[("models/tri.gltf", gltf), ("models/tri.bin", bin)]);
    engine.svc().register_default_decoders(engine._dir.path());
    let file = uuid_of("models/tri.gltf");
    let part = AssetUUID::sub_asset(file, "mesh0/prim0");
    for uuid in [file, part] {
        let loaded = engine.svc().load::<Mesh>(&uuid);
        assert!(loaded.is_ok(), "the premise: both are meshes that load");
    }
    // What landed is read, so the next frame sees what is freed after it.
    engine.frame();
    (engine, file, part)
}

#[test]
fn a_container_loaded_whole_stays_open_once_its_last_part_is_freed() {
    let (engine, file, part) = whole_and_part_loaded();

    free(&engine.store, kinds::MESH, part);
    engine.frame();

    assert!(engine.svc().containers.opened(&file).is_some());
}

/// The part still held is announced with its container; once both are freed,
/// a change names the container alone.
#[test]
fn the_parts_of_a_freed_container_are_forgotten_once_none_is_held() {
    let (engine, file, part) = whole_and_part_loaded();

    free(&engine.store, kinds::MESH, file);
    engine.frame();
    engine.svc().invalidate(&file);
    assert_eq!(drained_set(&engine.svc()), HashSet::from([file, part]));

    let (engine, file, part) = whole_and_part_loaded();
    free(&engine.store, kinds::MESH, file);
    free(&engine.store, kinds::MESH, part);
    engine.frame();
    engine.svc().invalidate(&file);
    assert_eq!(drained_set(&engine.svc()), HashSet::from([file]));
}

/// Loads the mesh and scene parts of the glTF at `models/tri.gltf` into a new
/// engine; returns the engine, the glTF, the mesh and the scene.
fn two_parts_loaded() -> (Engine, AssetUUID, AssetUUID, AssetUUID) {
    let (gltf, bin) = triangle_gltf("tri.bin");
    let engine = Engine::new(&[("models/tri.gltf", gltf), ("models/tri.bin", bin)]);
    engine.svc().register_default_decoders(engine._dir.path());
    let file = uuid_of("models/tri.gltf");
    let mesh = AssetUUID::sub_asset(file, "mesh0/prim0");
    let scene = AssetUUID::sub_asset(file, "scene");
    assert!(engine.svc().load::<Mesh>(&mesh).is_ok());
    assert!(engine
        .svc()
        .load::<khora_data::scene::PrefabAsset>(&scene)
        .is_ok());
    engine.frame();
    (engine, file, mesh, scene)
}

/// A change of the file names the parts still held, never one freed.
#[test]
fn a_freed_part_is_announced_with_its_container_no_more() {
    let (engine, file, mesh, scene) = two_parts_loaded();

    free(&engine.store, kinds::MESH, mesh);
    engine.frame();
    engine.svc().invalidate(&file);
    assert_eq!(drained_set(&engine.svc()), HashSet::from([file, scene]));

    let (engine, file, mesh, scene) = two_parts_loaded();
    free(&engine.store, kinds::MESH, mesh);
    free(&engine.store, kinds::PREFAB, scene);
    engine.frame();
    engine.svc().invalidate(&file);
    assert_eq!(drained_set(&engine.svc()), HashSet::from([file]));
}

/// A part whose last good copy is held, not decoded again yet, is still
/// announced once its container's own copy or another part is freed.
#[test]
fn a_part_held_while_its_file_changes_stays_announced() {
    let (engine, file, part) = whole_and_part_loaded();
    engine.svc().invalidate(&file);
    drained_set(&engine.svc());
    free(&engine.store, kinds::MESH, file);
    engine.frame();
    engine.svc().invalidate(&file);
    assert_eq!(drained_set(&engine.svc()), HashSet::from([file, part]));

    let (engine, file, mesh, scene) = two_parts_loaded();
    engine.svc().invalidate(&file);
    drained_set(&engine.svc());
    free(&engine.store, kinds::MESH, mesh);
    engine.frame();
    engine.svc().invalidate(&file);
    assert_eq!(drained_set(&engine.svc()), HashSet::from([file, scene]));
}

/// Sheds the copy of `kind` the store holds under `uuid`, as the eviction sheds it.
fn shed(store: &AssetStore, kind: khora_core::asset::AssetKind, uuid: AssetUUID) {
    let binding =
        khora_data::assets::AssetValueRegistration::of_kind(kind).expect("the kind is bound");
    assert!((binding.shed)(store, uuid), "the premise: the copy is shed");
}

/// Returns what [`READER`] reads of the textures under `uuid` since its last read.
fn texture_arrivals(store: &AssetStore, uuid: AssetUUID) -> Vec<ArrivalKind> {
    match store.store::<CpuTexture>().read().unwrap().arrivals(READER) {
        ArrivalsRead::Since(arrivals) => arrivals
            .into_iter()
            .filter(|arrival| arrival.uuid == uuid)
            .map(|arrival| arrival.kind)
            .collect(),
        ArrivalsRead::Resync => panic!("the store is watched first"),
    }
}

/// Returns the generation of the texture the store keeps under `uuid`.
fn texture_generation(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    store
        .store::<CpuTexture>()
        .read()
        .unwrap()
        .generation(&uuid)
}

/// Decodes the texture at [`ALBEDO`] into `engine`, then sheds it; returns it and its generation.
fn decoded_then_shed(engine: &Engine) -> (NamedAsset, u64) {
    let albedo = NamedAsset::asset(uuid_of(ALBEDO), kinds::TEXTURE);
    engine.svc().request_named(albedo);
    assert_eq!(engine.frame(), 1, "the premise: the texture is decoded");
    let generation =
        texture_generation(&engine.store, albedo.uuid).expect("the premise: it landed");
    let _ = engine
        .store
        .store::<CpuTexture>()
        .read()
        .unwrap()
        .arrivals(READER);
    shed(&engine.store, kinds::TEXTURE, albedo.uuid);
    (albedo, generation)
}

/// **A shed copy is not forgotten by the service.**
///
/// Its bytes are gone, not the copy: the next boundary asks nothing, and the
/// service still counts it served and current.
#[test]
fn a_shed_copy_is_not_forgotten_by_the_service() {
    let engine = Engine::new(&[(ALBEDO, png(2, 2))]);
    let (albedo, _) = decoded_then_shed(&engine);

    assert_eq!(engine.frame(), 0, "nothing is filed");

    let svc = engine.svc();
    assert!(svc.served.contains(&albedo.uuid), "still served");
    assert!(
        svc.current
            .contains(&(albedo.uuid, TypeId::of::<CpuTexture>())),
        "still current: its file did not change"
    );
}

/// **A restore keeps the generation when the file did not change.**
///
/// The shed texture is asked back: decoded once from its file, it is put
/// back under its generation, read as restored, so nothing made from it is
/// made again, and no change is announced.
#[test]
fn a_restore_keeps_the_generation_when_the_file_did_not_change() {
    let engine = Engine::new(&[(ALBEDO, png(2, 2))]);
    let (albedo, generation) = decoded_then_shed(&engine);
    engine.frame();

    engine.svc().request_restore(albedo);
    assert_eq!(engine.frame(), 1, "decoded from its file once");

    assert!(
        engine
            .store
            .store::<CpuTexture>()
            .read()
            .unwrap()
            .contains(&albedo.uuid),
        "the texture is held again"
    );
    assert_eq!(
        texture_generation(&engine.store, albedo.uuid),
        Some(generation),
        "under the generation it kept"
    );
    assert_eq!(
        texture_arrivals(&engine.store, albedo.uuid),
        vec![ArrivalKind::Shed, ArrivalKind::Restored],
        "read as shed, then restored: no new value"
    );
    assert!(
        drained_set(&engine.svc()).is_empty(),
        "no change is announced"
    );
    assert_eq!(engine.svc().request_named(albedo), RequestState::Ready);
}

/// **A restore after an edit is a change.**
///
/// The texture's file changes while it is shed: asked back, its new pixels
/// land as a new value, under a new generation, read as replaced, so what was
/// made from it is made again.
#[test]
fn a_restore_after_an_edit_is_a_change() {
    let engine = Engine::new(&[(ALBEDO, png(2, 2))]);
    let (albedo, generation) = decoded_then_shed(&engine);
    engine.frame();

    write_files(engine._dir.path(), &[(ALBEDO, png(4, 4))]);
    engine.svc().invalidate(&albedo.uuid);
    engine.svc().request_restore(albedo);
    assert_eq!(engine.frame(), 1, "decoded from its new file once");

    let width = engine
        .store
        .store::<CpuTexture>()
        .read()
        .unwrap()
        .get(&albedo.uuid)
        .map(|texture| texture.size.width);
    assert_eq!(width, Some(4), "the new pixels landed");
    assert_ne!(
        texture_generation(&engine.store, albedo.uuid),
        Some(generation),
        "a new value, a new generation"
    );
    assert_eq!(
        texture_arrivals(&engine.store, albedo.uuid),
        vec![ArrivalKind::Shed, ArrivalKind::Replaced],
        "read as shed, then replaced"
    );
}

/// **A glTF part shed is read again from its container under its generation.**
///
/// The mesh part loaded on the calling thread can be read again; shed and asked
/// back, it is extracted once more and put back under the generation it kept.
#[test]
fn a_shed_gltf_part_is_restored_under_its_generation() {
    let (gltf, bin) = triangle_gltf("tri.bin");
    let engine = Engine::new(&[("models/tri.gltf", gltf), ("models/tri.bin", bin)]);
    engine.svc().register_default_decoders(engine._dir.path());
    let file = uuid_of("models/tri.gltf");
    let mesh = AssetUUID::sub_asset(file, "mesh0/prim0");
    assert!(
        engine.svc().load::<Mesh>(&mesh).is_ok(),
        "the mesh part loads"
    );
    let generation = engine
        .store
        .store::<Mesh>()
        .read()
        .unwrap()
        .generation(&mesh);
    assert!(
        generation.is_some_and(|generation| engine
            .store
            .ledger::<khora_data::assets::Rereadable>()
            .can_read_again(mesh, generation)),
        "a part loaded from its file can be read again"
    );
    shed(&engine.store, kinds::MESH, mesh);

    engine
        .svc()
        .request_restore(NamedAsset::asset(mesh, kinds::MESH));
    assert_eq!(engine.frame(), 1, "extracted once more");

    let meshes = engine.store.store::<Mesh>();
    let meshes = meshes.read().unwrap();
    assert!(meshes.contains(&mesh), "the part is held again");
    assert_eq!(meshes.generation(&mesh), generation, "under its generation");
}
