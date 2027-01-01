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

//! Loading through the index and the IO: raw bytes, a replaced index, a
//! failed load remembered, and integrity checked against a manifest.

use super::*;

#[test]
fn vfs_accessor_returns_underlying_vfs() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("textures")).unwrap();
    fs::write(dir.path().join("textures").join("a.png"), b"PNG").unwrap();
    let bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();
    let svc = AssetService::new(
        &bytes,
        Box::new(MockIo {
            files: HashMap::new(),
        }),
        None,
    )
    .unwrap();
    assert_eq!(svc.index().asset_count(), 1);
}

#[test]
fn load_raw_returns_bytes_without_decode() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("scenes")).unwrap();
    fs::write(dir.path().join("scenes").join("a.kscene"), b"SCN").unwrap();
    let bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();

    let mut files = HashMap::new();
    files.insert(std::path::PathBuf::from("scenes/a.kscene"), b"SCN".to_vec());
    let mut svc = AssetService::new(&bytes, Box::new(MockIo { files }), None).unwrap();

    let uuid = AssetUUID::new_v5("scenes/a.kscene");
    let raw = svc.load_raw(&uuid).unwrap();
    assert_eq!(raw, b"SCN");
}

#[test]
fn reindex_swaps_vfs() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("textures")).unwrap();
    fs::write(dir.path().join("textures").join("a.png"), b"PNG").unwrap();
    let bytes_a = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();
    let mut svc = AssetService::new(
        &bytes_a,
        Box::new(MockIo {
            files: HashMap::new(),
        }),
        None,
    )
    .unwrap();
    assert_eq!(svc.index().asset_count(), 1);

    // Add another asset, rebuild, reindex.
    fs::write(dir.path().join("textures").join("b.png"), b"PNG2").unwrap();
    let bytes_b = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();
    svc.reindex(&bytes_b).unwrap();
    assert_eq!(svc.index().asset_count(), 2);

    let new_uuid = AssetUUID::new_v5("textures/b.png");
    assert!(svc.index().get_metadata(&new_uuid).is_some());
}

#[test]
fn invalidate_returns_false_when_nothing_cached() {
    let dir = tempdir().unwrap();
    let bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();
    let mut svc = AssetService::new(
        &bytes,
        Box::new(MockIo {
            files: HashMap::new(),
        }),
        None,
    )
    .unwrap();
    assert!(!svc.invalidate(&AssetUUID::new_v5("missing")));
}

#[test]
fn a_failed_load_is_remembered_until_it_changes_or_the_index_is_replaced() {
    let dir = tempdir().unwrap();
    let bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();
    let mut svc = AssetService::new(
        &bytes,
        Box::new(MockIo {
            files: HashMap::new(),
        }),
        None,
    )
    .unwrap();
    let missing = AssetUUID::new_v5("missing");
    assert!(!svc.has_failed(&missing), "never tried");

    assert!(svc
        .load::<khora_core::renderer::api::resource::CpuTexture>(&missing)
        .is_err());
    assert!(svc.has_failed(&missing));

    svc.invalidate(&AssetUUID::new_v5("another"));
    assert!(
        svc.has_failed(&missing),
        "a change to another asset keeps the failure"
    );
    svc.invalidate(&missing);
    assert!(
        !svc.has_failed(&missing),
        "a change to it forgets the failure"
    );

    assert!(svc
        .load::<khora_core::renderer::api::resource::CpuTexture>(&missing)
        .is_err());
    svc.reindex(&bytes).unwrap();
    assert!(!svc.has_failed(&missing), "a new index forgets the failure");
}

#[test]
fn load_raw_verifies_against_manifest_and_rejects_corruption() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join("scenes")).unwrap();
    let payload = b"SCENE-PAYLOAD";
    fs::write(dir.path().join("scenes").join("a.kscene"), payload).unwrap();
    let index_bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();

    let uuid = AssetUUID::new_v5("scenes/a.kscene");

    // Build a manifest matching the genuine payload.
    let mut manifest = PackManifest::new();
    manifest.insert(uuid, payload);

    // Mock returns the genuine payload — verification should pass.
    let mut files = HashMap::new();
    files.insert(
        std::path::PathBuf::from("scenes/a.kscene"),
        payload.to_vec(),
    );
    let mut svc = AssetService::new(
        &index_bytes,
        Box::new(MockIo { files }),
        Some(manifest.clone()),
    )
    .unwrap();
    let raw = svc.load_raw(&uuid).unwrap();
    assert_eq!(raw, payload);

    // Same uuid and manifest, other bytes: verification fails.
    let mut bad_files = HashMap::new();
    bad_files.insert(
        std::path::PathBuf::from("scenes/a.kscene"),
        b"CORRUPTED-PAY".to_vec(),
    );
    let mut svc_bad = AssetService::new(
        &index_bytes,
        Box::new(MockIo { files: bad_files }),
        Some(manifest),
    )
    .unwrap();
    let err = svc_bad.load_raw(&uuid).unwrap_err();
    let msg = format!("{:#}", err);
    assert!(
        msg.contains("integrity") || msg.contains("BLAKE3") || msg.contains("size mismatch"),
        "expected integrity error, got: {}",
        msg
    );
}

/// A service swapped into the engine's place asks for what the references
/// name to be read whole again, as what was in flight is dropped; read once,
/// the ask is cleared.
#[test]
fn a_swapped_in_service_asks_for_a_reconcile() {
    let mut outgoing = AssetService::empty();
    let mut incoming = AssetService::empty();
    let _ = incoming.take_reconcile();

    incoming.adopt_decode_requests(&mut outgoing);

    assert!(
        incoming.take_reconcile(),
        "the service moving in asks for a reconcile"
    );
    assert!(!incoming.take_reconcile(), "read once, it is clear");
}

/// What a service decodes is counted and timed in the registry it is given, and
/// the service that takes its place goes on there.
#[test]
fn decodes_are_recorded_across_a_swap() {
    use khora_core::asset::ScriptModule;
    use khora_core::telemetry::metrics::{MetricId, MetricValue};
    let registry = khora_telemetry::MetricsRegistry::new();
    let mut outgoing = AssetService::empty();
    let mut incoming = AssetService::empty();
    outgoing.register_inventory_decoders();
    incoming.register_inventory_decoders();
    let decode = |service: &AssetService| {
        (service.reader.decoders)
            .decode::<ScriptModule>(
                khora_core::asset::kinds::SCRIPT.name(),
                b"fn void Main() { }",
            )
            .expect("the script decodes")
    };
    decode(&outgoing);

    outgoing.record_decodes_in(&registry);
    decode(&outgoing);
    incoming.adopt_decode_requests(&mut outgoing);
    decode(&incoming);

    let read = |name| {
        registry
            .get_metric(&MetricId::new("assets", name))
            .expect("the series is registered")
            .value
    };
    assert_eq!(read("decoded_total").as_counter(), Some(2));
    let MetricValue::Histogram { samples, .. } = read("decode_time") else {
        panic!("the decode time is a histogram");
    };
    assert_eq!(samples.len(), 2);
}

/// An invalidated asset asks for a reconcile, so what names it is asked
/// again; read once, the ask is cleared.
#[test]
fn an_invalidated_asset_asks_for_a_reconcile() {
    let mut svc = AssetService::empty();
    let _ = svc.take_reconcile();

    svc.invalidate(&AssetUUID::new_v5("materials/brick.kmat"));

    assert!(svc.take_reconcile(), "an invalidation asks for a reconcile");
    assert!(!svc.take_reconcile(), "read once, it is clear");
}

/// A replaced index asks for a reconcile: what left or came back is asked
/// again by what names it.
#[test]
fn a_replaced_index_asks_for_a_reconcile() {
    let dir = tempdir().unwrap();
    let bytes = IndexBuilder::new(crate::trust::FileGuard::new(
        dir.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ))
    .build_index_bytes()
    .unwrap();
    let mut svc = AssetService::empty();
    let _ = svc.take_reconcile();

    svc.reindex(&bytes).expect("the index is replaced");

    assert!(svc.take_reconcile(), "a reindex asks for a reconcile");
    assert!(!svc.take_reconcile(), "read once, it is clear");
}

/// A decode filed is in flight until it is taken in, failed or not.
#[test]
fn a_filed_decode_is_in_flight_until_taken_in() {
    use khora_core::renderer::api::gpu_scene::Mesh;

    let uuid = AssetUUID::new_v5("meshes/late.obj");
    let key = (uuid, std::any::TypeId::of::<Mesh>());
    let mut svc = AssetService::empty();
    assert!(svc.in_flight().is_empty(), "nothing filed yet");

    assert!(matches!(
        svc.request::<Mesh>(&uuid),
        crate::asset::Requested::Pending
    ));
    assert_eq!(
        svc.in_flight(),
        std::collections::HashSet::from([key]),
        "the filed decode is in flight"
    );

    svc.take_in(khora_core::asset::Decoded {
        uuid,
        type_id: key.1,
        value: Err("no such file".to_owned()),
        external_files: Vec::new(),
    });
    assert!(
        svc.in_flight().is_empty(),
        "a decode taken in is no longer in flight"
    );
}
