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

//! Compile-level guard over `khora_io`'s public surface, plus the paths
//! other crates of the workspace use.
//!
//! Every `pub` item reachable through a `pub` path is named here at its full
//! path: each `pub mod`, the `pub use` re-exports, their types, free functions,
//! constants, type aliases, public fields, enum variants (matched
//! exhaustively), inherent `pub` methods (turbofished where generic), and the
//! trait impls. A reorganisation that moves code between files must keep every
//! one of these paths valid, so this module stops compiling the moment one
//! disappears.
//!
//! Re-exports are also checked for *identity*: a `pub use` that starts pointing
//! at a different item with the same name is a compile error (`same_type` for
//! types, `same_item` for functions).
//!
//! The list was generated from `khora_io`'s rustdoc JSON, so it is complete for the
//! tree it was written against. Nothing is constructed; the tests only have to
//! type-check.
//!
//! `khora_io::serialization` is a single-file module holding
//! `SerializationService` and its error; the strategies it drives live at
//! `khora_data::scene`, and are not re-exported here.

use std::any::type_name;
use std::marker::PhantomData;

/// Compiles only when both arguments name the same type.
fn same_type<T: ?Sized>(_: PhantomData<T>, _: PhantomData<T>) {}

/// Compiles only when both references point at the same item (two distinct
/// `fn` items never share a type, and `&fn-item` does not coerce).
fn same_item<T>(_: &T, _: &T) {}

fn is_asset_decoder_box_dyn_material<
    T: khora_io::asset::AssetDecoder<Box<dyn khora_core::asset::Material>>,
>() {
}
fn is_asset_decoder_cpu_shader_source<
    T: khora_io::asset::AssetDecoder<khora_core::renderer::api::shader::CpuShaderSource>,
>() {
}
fn is_asset_decoder_cpu_texture<
    T: khora_io::asset::AssetDecoder<khora_core::renderer::api::resource::CpuTexture>,
>() {
}
fn is_asset_decoder_font<T: khora_io::asset::AssetDecoder<khora_core::asset::font::Font>>() {}
fn is_asset_decoder_mesh<
    T: khora_io::asset::AssetDecoder<khora_core::renderer::api::gpu_scene::Mesh>,
>() {
}
fn is_asset_decoder_script_module<
    T: khora_io::asset::AssetDecoder<khora_core::asset::ScriptModule>,
>() {
}
fn is_asset_decoder_sound_data<T: khora_io::asset::AssetDecoder<khora_data::assets::SoundData>>() {}
fn is_asset_io<T: khora_io::asset::AssetIo>() {}
fn is_asset_writer<T: khora_io::asset::AssetWriter>() {}
fn is_send_sync_static<T: Send + Sync + 'static>() {}
fn is_send_static<T: Send + 'static>() {}
fn is_clone<T: Clone>() {}
fn is_collect<T: inventory::Collect>() {}

/// A container that opens nothing, to name the generic container items.
struct NoContainer;

impl khora_io::asset::AssetContainer for NoContainer {
    fn open(
        &self,
        _bytes: &[u8],
        _source_path: &std::path::Path,
    ) -> anyhow::Result<std::sync::Arc<dyn std::any::Any + Send + Sync>> {
        anyhow::bail!("opens nothing")
    }

    fn extract(
        &self,
        _opened: &(dyn std::any::Any + Send + Sync),
        _container: khora_core::asset::AssetUUID,
        _label: &str,
        _type_name: &str,
    ) -> anyhow::Result<Box<dyn std::any::Any + Send>> {
        anyhow::bail!("extracts nothing")
    }
}
fn is_copy<T: Copy>() {}
fn is_debug<T: std::fmt::Debug>() {}
fn is_default<T: Default>() {}
fn is_deserialize_owned<T: serde::de::DeserializeOwned>() {}
fn is_eq<T: Eq>() {}
fn is_gltf_resource_resolver<T: khora_io::asset::decoders::mesh::GltfResourceResolver>() {}
fn is_partial_eq<T: PartialEq>() {}
fn is_serialize<T: serde::Serialize>() {}
fn is_source_loader<T: khora_script::SourceLoader>() {}
fn is_supersedes<T: khora_core::event::Supersedes>() {}

// ---------------------------------------------------------------------------
// Every `pub mod`, down to the leaves.
// ---------------------------------------------------------------------------

#[allow(unused_imports)]
mod every_pub_mod {
    use khora_io::asset as _;
    use khora_io::asset::audio as _;
    use khora_io::asset::decoders as _;
    use khora_io::asset::decoders::audio as _;
    use khora_io::asset::decoders::font as _;
    use khora_io::asset::decoders::material as _;
    use khora_io::asset::decoders::mesh as _;
    use khora_io::asset::decoders::script as _;
    use khora_io::asset::decoders::shader as _;
    use khora_io::asset::decoders::texture as _;
    use khora_io::asset::font as _;
    use khora_io::asset::material as _;
    use khora_io::asset::mesh as _;
    use khora_io::asset::script as _;
    use khora_io::asset::shader as _;
    use khora_io::asset::texture as _;
    use khora_io::checkpoints as _;
    use khora_io::game_saves as _;
    use khora_io::levels as _;
    use khora_io::script as _;
    use khora_io::script::compile as _;
    use khora_io::script::declared_relayout as _;
    use khora_io::script::hot_reload as _;
    use khora_io::script::layout as _;
    use khora_io::script::mirror as _;
    use khora_io::script::mounted as _;
    use khora_io::serialization as _;
    use khora_io::systems as _;
    use khora_io::systems::asset_resolver as _;
    use khora_io::systems::shader_hot_reload as _;
    use khora_io::zones as _;
}

// ---------------------------------------------------------------------------
// Public fields (read through a reference) and enum variants (matched
// exhaustively). Nothing is constructed.
// ---------------------------------------------------------------------------

fn asset_change_event_fields(x: &khora_io::asset::AssetChangeEvent) {
    let _ = (&x.kind, &x.root, &x.rel_path);
}

fn asset_change_kind_variants(x: &khora_io::asset::AssetChangeKind) {
    match x {
        khora_io::asset::AssetChangeKind::Created => {}
        khora_io::asset::AssetChangeKind::Modified => {}
        khora_io::asset::AssetChangeKind::Removed => {}
        khora_io::asset::AssetChangeKind::Rescan => {}
    }
}

fn declared_relayout_fields(x: &khora_io::script::declared_relayout::DeclaredRelayout) {
    let _ = (&x.module, &x.report);
}

fn decoder_registration_fields(x: &khora_io::asset::DecoderRegistration) {
    let _: (
        &khora_core::asset::AssetKind,
        _,
        &Option<khora_io::asset::DependenciesOf>,
    ) = (&x.kind, &x.register, &x.dependencies_of);
}

fn sub_asset_entry_fields(x: &khora_io::asset::SubAssetEntry) {
    let _ = (&x.label, &x.type_name);
}

fn external_file_lister_registration_fields(x: &khora_io::asset::ExternalFileListerRegistration) {
    let _ = (&x.type_name, &x.list);
}

fn sub_asset_lister_registration_fields(x: &khora_io::asset::SubAssetListerRegistration) {
    let _ = (&x.type_name, &x.list);
}

fn asset_container_trait_items<T: khora_io::asset::AssetContainer>() {
    let _ = T::open;
    let _ = T::extract;
}

fn external_file_record_fields(x: &khora_io::asset::ExternalFileRecord) {
    let _ = (&x.path, &x.blake3, &x.size);
}

fn packed_file_fields(x: &khora_io::asset::PackedFile) {
    let _ = (
        &x.path,
        &x.offset,
        &x.size,
        &x.uncompressed_size,
        &x.compression,
    );
}

fn manifest_entry_fields(x: &khora_io::asset::ManifestEntry) {
    let _ = (&x.uuid, &x.blake3, &x.size);
}

fn decoded_fields(x: &khora_io::asset::Decoded) {
    let _: &khora_core::asset::AssetUUID = &x.uuid;
    let _: &std::any::TypeId = &x.type_id;
    let _: &Result<Box<dyn std::any::Any + Send>, String> = &x.value;
    let _: &Vec<(khora_core::asset::AssetUUID, Vec<String>)> = &x.external_files;
}

fn pack_header_fields(x: &khora_io::asset::PackHeader) {
    let _ = (&x.format_version, &x.asset_count, &x.flags);
}

fn pack_output_fields(x: &khora_io::asset::PackOutput) {
    let _ = (&x.index_bin, &x.data_pack, &x.manifest_bin, &x.asset_count);
    let _: &Vec<khora_io::asset::LeftOutFile> = &x.left_out;
}

fn left_out_file_fields(x: &khora_io::asset::LeftOutFile) {
    let _: (&String, &khora_io::asset::LeftOutReason) = (&x.path, &x.reason);
}

fn left_out_reason_variants(x: &khora_io::asset::LeftOutReason) {
    match x {
        khora_io::asset::LeftOutReason::Refused(_) => {}
        khora_io::asset::LeftOutReason::Missing => {}
    }
}

fn pack_progress_variants(x: &khora_io::asset::PackProgress) {
    match x {
        khora_io::asset::PackProgress::Started { .. } => {}
        khora_io::asset::PackProgress::Finished { .. } => {}
        khora_io::asset::PackProgress::Failed { .. } => {}
    }
}

fn serialization_service_error_variants(x: &khora_io::serialization::SerializationServiceError) {
    match x {
        khora_io::serialization::SerializationServiceError::SaveFailed(..) => {}
        khora_io::serialization::SerializationServiceError::ReadFailed(..) => {}
        khora_io::serialization::SerializationServiceError::LoadFailed(..) => {}
        khora_io::serialization::SerializationServiceError::OtherLevel { saved, loaded } => {
            let _: [&Option<khora_core::asset::AssetUUID>; 2] = [saved, loaded];
        }
        khora_io::serialization::SerializationServiceError::NotWritten { path, error } => {
            let _: (&std::path::PathBuf, &std::io::Error) = (path, error);
        }
        khora_io::serialization::SerializationServiceError::NotRead { path, why, former } => {
            let _: (&std::path::PathBuf, &Option<std::path::PathBuf>) = (path, former);
            let _: &khora_io::game_saves::SaveUnreadable = why;
        }
        khora_io::serialization::SerializationServiceError::SectionUnread(unread) => {
            let _: &khora_data::scene::SectionUnread = unread;
        }
    }
}

fn save_unreadable_variants(x: &khora_io::game_saves::SaveUnreadable) {
    match x {
        khora_io::game_saves::SaveUnreadable::File(error) => {
            let _: &khora_io::trust::ReadError = error;
        }
        khora_io::game_saves::SaveUnreadable::Content(error) => {
            let _: &khora_data::scene::SceneFileReadError = error;
        }
        khora_io::game_saves::SaveUnreadable::NoSave(why) => {
            let _: &String = why;
        }
    }
}

fn save_end_variants(x: &khora_io::game_saves::SaveEnd) {
    match x {
        khora_io::game_saves::SaveEnd::Written(left_out) => {
            let _: &Vec<khora_data::scene::record::ReportEntry> = left_out;
        }
        khora_io::game_saves::SaveEnd::Replaced => {}
    }
}
fn checkpoint_refused_variants(x: &khora_io::checkpoints::CheckpointRefused) {
    match x {
        khora_io::checkpoints::CheckpointRefused::TooMany { max } => {
            let _: &usize = max;
        }
    }
}

fn zone_refused_variants(x: &khora_io::zones::ZoneRefused) {
    match x {
        khora_io::zones::ZoneRefused::AlreadyOpen { zone } => {
            let _: &khora_core::ecs::ZoneId = zone;
        }
        khora_io::zones::ZoneRefused::OtherLevel { zone, kept } => {
            let _: (&khora_core::ecs::ZoneId, &khora_core::asset::AssetUUID) = (zone, kept);
        }
        khora_io::zones::ZoneRefused::NoLevels => {}
    }
}
fn zone_stage_variants(x: &khora_io::zones::ZoneStage) {
    match x {
        khora_io::zones::ZoneStage::Opening | khora_io::zones::ZoneStage::Open => {}
        khora_io::zones::ZoneStage::Closed { problem } => {
            let _: &Option<String> = problem;
        }
    }
}

// ---------------------------------------------------------------------------
// Trait items, named through a generic parameter. A generic body is
// type-checked where it is written, so these need no implementor and are
// never instantiated. A re-exported trait is checked for identity by
// forwarding a bound both ways.
// ---------------------------------------------------------------------------

#[allow(dead_code)]
mod trait_items {
    fn asset_decoder_trait_items<
        T: khora_io::asset::AssetDecoder<khora_data::assets::SoundData>,
    >() {
        let _ = <T as khora_io::asset::AssetDecoder<khora_data::assets::SoundData>>::load;
        let _ = <T as khora_io::asset::AssetDecoder<khora_data::assets::SoundData>>::load_at;
    }

    fn asset_io_trait_items<T: khora_io::asset::AssetIo>() {
        let _ = <T as khora_io::asset::AssetIo>::load_bytes;
        let _ = <T as khora_io::asset::AssetIo>::load_project_file;
    }

    fn asset_writer_trait_items<T: khora_io::asset::AssetWriter>() {
        let _ = <T as khora_io::asset::AssetWriter>::write_bytes;
    }

    fn gltf_resource_resolver_trait_items<
        T: khora_io::asset::decoders::mesh::GltfResourceResolver,
    >() {
        let _ = <T as khora_io::asset::decoders::mesh::GltfResourceResolver>::resolve_buffer;
        let _ = <T as khora_io::asset::decoders::mesh::GltfResourceResolver>::resolve_image;
    }

    fn gltf_resource_resolver_trait_identity<T: khora_io::asset::decoders::GltfResourceResolver>() {
        gltf_resource_resolver_trait_items::<T>();
    }

    fn gltf_resource_resolver_trait_identity_rev<
        T: khora_io::asset::decoders::mesh::GltfResourceResolver,
    >() {
        gltf_resource_resolver_trait_identity::<T>();
    }

    fn gltf_resource_resolver_trait_identity_2<T: khora_io::asset::mesh::GltfResourceResolver>() {
        gltf_resource_resolver_trait_items::<T>();
    }

    fn gltf_resource_resolver_trait_identity_2_rev<
        T: khora_io::asset::decoders::mesh::GltfResourceResolver,
    >() {
        gltf_resource_resolver_trait_identity_2::<T>();
    }

    fn gltf_resource_resolver_trait_identity_3<T: khora_io::asset::GltfResourceResolver>() {
        gltf_resource_resolver_trait_items::<T>();
    }

    fn gltf_resource_resolver_trait_identity_3_rev<
        T: khora_io::asset::decoders::mesh::GltfResourceResolver,
    >() {
        gltf_resource_resolver_trait_identity_3::<T>();
    }
}

#[test]
fn module_asset_paths_still_resolve() {
    let _ = type_name::<khora_io::asset::AssetChangeEvent>();
    let _ = asset_change_event_fields as fn(&khora_io::asset::AssetChangeEvent);
    is_debug::<khora_io::asset::AssetChangeEvent>();
    is_clone::<khora_io::asset::AssetChangeEvent>();
    is_supersedes::<khora_io::asset::AssetChangeEvent>();
    let _ = type_name::<khora_io::asset::AssetChangeKind>();
    let _ = asset_change_kind_variants as fn(&khora_io::asset::AssetChangeKind);
    is_debug::<khora_io::asset::AssetChangeKind>();
    is_clone::<khora_io::asset::AssetChangeKind>();
    is_partial_eq::<khora_io::asset::AssetChangeKind>();
    is_eq::<khora_io::asset::AssetChangeKind>();
    // trait `khora_io::asset::AssetDecoder`: see `asset_decoder_trait_items`
    let _ = type_name::<khora_io::asset::AssetIdRegistry>();
    let _: fn(
        &khora_io::trust::FileGuard,
    ) -> Result<khora_io::asset::AssetIdRegistry, khora_io::trust::ReadError> =
        khora_io::asset::AssetIdRegistry::load;
    let _: fn(&khora_io::trust::FileGuard) -> khora_io::asset::AssetIdRegistry =
        khora_io::asset::AssetIdRegistry::load_or_unread;
    let _: fn(std::path::PathBuf) -> khora_io::asset::AssetIdRegistry =
        khora_io::asset::AssetIdRegistry::unread;
    let _ = khora_io::asset::AssetIdRegistry::resolve;
    let _: fn(&khora_io::asset::AssetIdRegistry) -> bool =
        khora_io::asset::AssetIdRegistry::is_read;
    let _ = khora_io::asset::AssetIdRegistry::len;
    let _ = khora_io::asset::AssetIdRegistry::is_empty;
    let _ = khora_io::asset::AssetIdRegistry::freeze;
    let _ = khora_io::asset::AssetIdRegistry::rename;
    let _ = khora_io::asset::AssetIdRegistry::remove;
    let _ = khora_io::asset::AssetIdRegistry::file_path;
    let _ = khora_io::asset::AssetIdRegistry::ensure_file;
    let _ = khora_io::asset::AssetIdRegistry::save;
    is_debug::<khora_io::asset::AssetIdRegistry>();
    is_clone::<khora_io::asset::AssetIdRegistry>();
    // trait `khora_io::asset::AssetIo`: see `asset_io_trait_items`
    let _ = type_name::<khora_io::asset::AssetService>();
    let _ = khora_io::asset::AssetService::new;
    let _ = khora_io::asset::AssetService::index;
    let _: fn(
        &mut khora_io::asset::AssetService,
        &str,
        khora_io::asset::decoders::audio::WavDecoder,
    ) = khora_io::asset::AssetService::register_decoder::<khora_data::assets::SoundData>;
    let _ = khora_io::asset::AssetService::register_inventory_decoders;
    let _: fn(
        &std::path::Path,
        &khora_io::asset::AssetIdRegistry,
        std::sync::Arc<khora_telemetry::MetricsRegistry>,
    ) -> anyhow::Result<khora_io::asset::AssetService> =
        khora_io::asset::AssetService::open_loose_files;
    let _: fn(&mut khora_io::asset::AssetService, &std::path::Path) =
        khora_io::asset::AssetService::register_default_decoders;
    let _ = khora_io::asset::AssetService::load::<khora_data::assets::SoundData>;
    let _ = khora_io::asset::AssetService::load_raw;
    let _ = khora_io::asset::AssetService::invalidate;
    let _ = khora_io::asset::AssetService::invalidate_through;
    let _ = khora_io::asset::AssetService::reindex;
    let _ = khora_io::asset::AssetService::load_count;
    let _ = khora_io::asset::AssetService::cached_count;
    let _ = khora_io::asset::AssetService::request_named;
    let _ = khora_io::asset::AssetService::store;
    let _ = khora_io::asset::AssetService::use_store;
    let _ = [
        khora_io::asset::RequestState::Ready,
        khora_io::asset::RequestState::Pending,
        khora_io::asset::RequestState::Failed,
    ];
    let _: fn(&khora_io::asset::AssetService) -> std::sync::Arc<khora_io::asset::AssetReader> =
        khora_io::asset::AssetService::reader;
    let _ = type_name::<khora_io::asset::AssetReader>();
    let _: fn(
        &khora_io::asset::AssetReader,
        &khora_core::asset::AssetUUID,
        std::any::TypeId,
    ) -> khora_io::asset::Decoded = khora_io::asset::AssetReader::decode;
    let _: fn(
        &khora_io::asset::AssetReader,
        khora_io::trust::ProjectFile,
    ) -> anyhow::Result<Option<Vec<u8>>> = khora_io::asset::AssetReader::project_file;
    is_send_sync_static::<khora_io::asset::AssetReader>();
    let _ = type_name::<khora_io::asset::Decoded>();
    let _ = decoded_fields as fn(&khora_io::asset::Decoded);
    is_debug::<khora_io::asset::Decoded>();
    is_send_static::<khora_io::asset::Decoded>();
    let _ = type_name::<khora_io::asset::AssetWatcher>();
    let _: fn(std::path::PathBuf) -> anyhow::Result<khora_io::asset::AssetWatcher> =
        khora_io::asset::AssetWatcher::new;
    let _: fn(std::path::PathBuf, u32) -> anyhow::Result<khora_io::asset::AssetWatcher> =
        khora_io::asset::AssetWatcher::with_events_per_second;
    let _ = khora_io::asset::AssetWatcher::assets_root;
    let _ = khora_io::asset::AssetWatcher::poll_for;
    let _ = khora_io::asset::AssetWatcher::dropped;
    // trait `khora_io::asset::AssetWriter`: see `asset_writer_trait_items`
    let _ = type_name::<khora_io::asset::SubAssetEntry>();
    let _ = sub_asset_entry_fields as fn(&khora_io::asset::SubAssetEntry);
    is_debug::<khora_io::asset::SubAssetEntry>();
    let _ = type_name::<khora_io::asset::SubAssetListerRegistration>();
    let _ =
        sub_asset_lister_registration_fields as fn(&khora_io::asset::SubAssetListerRegistration);
    is_collect::<khora_io::asset::SubAssetListerRegistration>();
    let _ = type_name::<khora_io::asset::ExternalFileListerRegistration>();
    let _ = external_file_lister_registration_fields
        as fn(&khora_io::asset::ExternalFileListerRegistration);
    is_collect::<khora_io::asset::ExternalFileListerRegistration>();
    let _: fn(&str, &[u8], &std::path::Path) -> anyhow::Result<Vec<String>> =
        khora_io::asset::external_files_of;
    // trait `khora_io::asset::AssetContainer`: see `asset_container_trait_items`
    let _ = asset_container_trait_items::<NoContainer>;
    let _: fn(&str) -> bool = khora_io::asset::type_may_hold_sub_assets;
    let _ = khora_io::asset::AssetService::may_hold_sub_assets;
    let _: fn(&mut khora_io::asset::AssetService, &str, NoContainer) =
        khora_io::asset::AssetService::register_container;
    let _ = type_name::<khora_io::asset::DecoderRegistration>();
    let _ = type_name::<khora_io::asset::DependenciesOf>();
    let _ = decoder_registration_fields as fn(&khora_io::asset::DecoderRegistration);
    is_collect::<khora_io::asset::DecoderRegistration>();
    let _ = type_name::<khora_io::asset::DecoderRegistry>();
    let _ = khora_io::asset::DecoderRegistry::new;
    let _: fn(
        &mut khora_io::asset::DecoderRegistry,
        &str,
        khora_io::asset::decoders::audio::WavDecoder,
    ) = khora_io::asset::DecoderRegistry::register::<khora_data::assets::SoundData>;
    let _ = khora_io::asset::DecoderRegistry::decode::<khora_data::assets::SoundData>;
    let _ = khora_io::asset::DecoderRegistry::decode_at::<khora_data::assets::SoundData>;
    let _ = type_name::<khora_io::asset::FileLoader>();
    let _: fn(std::path::PathBuf) -> khora_io::asset::FileLoader = khora_io::asset::FileLoader::new;
    let _ = khora_io::asset::FileLoader::root;
    is_asset_io::<khora_io::asset::FileLoader>();
    is_asset_writer::<khora_io::asset::FileLoader>();
    let _ = type_name::<khora_io::asset::decoders::mesh::GltfDecoder>();
    let _ = type_name::<khora_io::asset::decoders::GltfDecoder>();
    let _ = type_name::<khora_io::asset::mesh::GltfDecoder>();
    let _ = type_name::<khora_io::asset::GltfDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::mesh::GltfDecoder>,
        PhantomData::<khora_io::asset::GltfDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::decoders::GltfDecoder>,
        PhantomData::<khora_io::asset::GltfDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::mesh::GltfDecoder>,
        PhantomData::<khora_io::asset::GltfDecoder>,
    );
    let _ = khora_io::asset::GltfDecoder::new;
    let _: fn(&[u8]) -> anyhow::Result<Vec<khora_io::asset::SubAssetEntry>> =
        khora_io::asset::list_gltf_sub_assets;
    let _: fn(&[u8], &std::path::Path) -> anyhow::Result<Vec<String>> =
        khora_io::asset::list_gltf_external_files;
    let _ = type_name::<khora_io::asset::GltfContainer>();
    let _ = type_name::<khora_io::asset::decoders::mesh::GltfContainer>();
    let _: fn(std::path::PathBuf) -> khora_io::asset::GltfContainer =
        khora_io::asset::GltfContainer::new;
    let _ = asset_container_trait_items::<khora_io::asset::GltfContainer>;
    is_clone::<khora_io::asset::GltfDecoder>();
    is_asset_decoder_mesh::<khora_io::asset::GltfDecoder>();
    let _ = type_name::<khora_io::asset::IndexBuilder<'static>>();
    let _ = khora_io::asset::IndexBuilder::new;
    let _ = khora_io::asset::IndexBuilder::with_registry;
    let _ = khora_io::asset::IndexBuilder::build_metadata;
    let _ = khora_io::asset::IndexBuilder::build_index_bytes;
    let _ = type_name::<khora_io::asset::ManifestEntry>();
    let _ = manifest_entry_fields as fn(&khora_io::asset::ManifestEntry);
    is_debug::<khora_io::asset::ManifestEntry>();
    is_clone::<khora_io::asset::ManifestEntry>();
    is_serialize::<khora_io::asset::ManifestEntry>();
    is_deserialize_owned::<khora_io::asset::ManifestEntry>();
    let _ = type_name::<khora_io::asset::decoders::mesh::MeshDispatcher>();
    let _ = type_name::<khora_io::asset::decoders::MeshDispatcher>();
    let _ = type_name::<khora_io::asset::mesh::MeshDispatcher>();
    let _ = type_name::<khora_io::asset::MeshDispatcher>();
    same_type(
        PhantomData::<khora_io::asset::decoders::mesh::MeshDispatcher>,
        PhantomData::<khora_io::asset::MeshDispatcher>,
    );
    same_type(
        PhantomData::<khora_io::asset::decoders::MeshDispatcher>,
        PhantomData::<khora_io::asset::MeshDispatcher>,
    );
    same_type(
        PhantomData::<khora_io::asset::mesh::MeshDispatcher>,
        PhantomData::<khora_io::asset::MeshDispatcher>,
    );
    let _ = khora_io::asset::MeshDispatcher::new;
    is_clone::<khora_io::asset::MeshDispatcher>();
    is_default::<khora_io::asset::MeshDispatcher>();
    is_asset_decoder_mesh::<khora_io::asset::MeshDispatcher>();
    let _ = type_name::<khora_io::asset::decoders::mesh::ObjDecoder>();
    let _ = type_name::<khora_io::asset::decoders::ObjDecoder>();
    let _ = type_name::<khora_io::asset::mesh::ObjDecoder>();
    let _ = type_name::<khora_io::asset::ObjDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::mesh::ObjDecoder>,
        PhantomData::<khora_io::asset::ObjDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::decoders::ObjDecoder>,
        PhantomData::<khora_io::asset::ObjDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::mesh::ObjDecoder>,
        PhantomData::<khora_io::asset::ObjDecoder>,
    );
    is_clone::<khora_io::asset::ObjDecoder>();
    is_default::<khora_io::asset::ObjDecoder>();
    is_asset_decoder_mesh::<khora_io::asset::ObjDecoder>();
    let _ = khora_io::asset::PACK_FLAG_LZ4;
    let _ = khora_io::asset::PACK_FLAG_MANIFEST;
    let _ = khora_io::asset::PACK_FORMAT_VERSION;
    let _ = khora_io::asset::PACK_HEADER_SIZE;
    let _ = khora_io::asset::PACK_MAGIC;
    let _ = type_name::<khora_io::asset::PackBuilder<'static>>();
    let _ = khora_io::asset::PackBuilder::new;
    let _ = khora_io::asset::PackBuilder::with_progress;
    let _ = khora_io::asset::PackBuilder::with_compression;
    let _ = khora_io::asset::PackBuilder::with_signer;
    let _ = type_name::<khora_io::asset::signing::PackKey>();
    let _ = type_name::<khora_io::asset::signing::PackSigner>();
    let _ = khora_io::asset::signing::PackSigner::load_or_create;
    let _ = khora_io::asset::signing::PackSigner::public_key;
    let _ = khora_io::asset::signing::PackSigner::sign;
    let _ = type_name::<khora_io::asset::signing::SignedManifest>();
    let _ = khora_io::asset::signing::SignedManifest::encode;
    let _ = khora_io::asset::signing::SignedManifest::decode;
    let _ = khora_io::asset::signing::SignedManifest::verify;
    let _ = type_name::<khora_io::asset::signing::PackSealError>();
    let _ = khora_io::asset::pack_key::stamped_pack_key;
    let _ = khora_io::asset::pack_key::stamp_pack_key;
    let _ = khora_io::asset::pack_key::slot_magic;
    let _ = khora_io::user_dirs::signing_dir;
    let _ = khora_io::asset::PackBuilder::build;
    let _ = type_name::<khora_io::asset::PackHeader>();
    let _ = pack_header_fields as fn(&khora_io::asset::PackHeader);
    let _ = khora_io::asset::PackHeader::to_bytes;
    let _ = khora_io::asset::PackHeader::current;
    is_debug::<khora_io::asset::PackHeader>();
    is_clone::<khora_io::asset::PackHeader>();
    is_copy::<khora_io::asset::PackHeader>();
    let _ = type_name::<khora_io::asset::PackLoader>();
    let _ = khora_io::asset::PackLoader::new;
    let _ = khora_io::asset::PackLoader::header;
    #[allow(clippy::type_complexity)]
    let _: fn(&mut Vec<u8>, u32, u32) -> anyhow::Result<()> =
        khora_io::asset::PackLoader::write_header;
    is_debug::<khora_io::asset::PackLoader>();
    is_asset_io::<khora_io::asset::PackLoader>();
    let _ = type_name::<khora_io::asset::PackManifest>();
    let _ = khora_io::asset::PackManifest::new;
    let _ = khora_io::asset::PackManifest::insert;
    let _ = khora_io::asset::PackManifest::encode;
    let _ = khora_io::asset::PackManifest::decode;
    let _ = khora_io::asset::PackManifest::is_empty;
    let _ = khora_io::asset::PackManifest::len;
    let _ = khora_io::asset::PackManifest::get;
    let _ = khora_io::asset::PackManifest::verify;
    let _ = khora_io::asset::PackManifest::insert_external_file
        as fn(&mut khora_io::asset::PackManifest, &str, &[u8]);
    let _ = khora_io::asset::PackManifest::external_file;
    let _ = khora_io::asset::PackManifest::verify_external_file;
    let _ = type_name::<khora_io::asset::ExternalFileRecord>();
    let _ = external_file_record_fields as fn(&khora_io::asset::ExternalFileRecord);
    is_debug::<khora_io::asset::ExternalFileRecord>();
    is_clone::<khora_io::asset::ExternalFileRecord>();
    is_serialize::<khora_io::asset::ExternalFileRecord>();
    is_deserialize_owned::<khora_io::asset::ExternalFileRecord>();
    let _ = type_name::<khora_io::asset::PackedFile>();
    let _ = packed_file_fields as fn(&khora_io::asset::PackedFile);
    let _ = khora_io::asset::PackedFile::source;
    is_debug::<khora_io::asset::PackedFile>();
    is_clone::<khora_io::asset::PackedFile>();
    is_serialize::<khora_io::asset::PackedFile>();
    is_deserialize_owned::<khora_io::asset::PackedFile>();
    is_debug::<khora_io::asset::PackManifest>();
    is_default::<khora_io::asset::PackManifest>();
    is_clone::<khora_io::asset::PackManifest>();
    let _ = type_name::<khora_io::asset::PackOutput>();
    let _ = pack_output_fields as fn(&khora_io::asset::PackOutput);
    let _ = left_out_file_fields as fn(&khora_io::asset::LeftOutFile);
    let _ = left_out_reason_variants as fn(&khora_io::asset::LeftOutReason);
    is_debug::<khora_io::asset::LeftOutFile>();
    is_clone::<khora_io::asset::LeftOutFile>();
    let _ = khora_io::asset::PackOutput::pack_bytes;
    is_debug::<khora_io::asset::PackOutput>();
    is_clone::<khora_io::asset::PackOutput>();
    let _ = type_name::<khora_io::asset::PackProgress>();
    let _ = pack_progress_variants as fn(&khora_io::asset::PackProgress);
    is_debug::<khora_io::asset::PackProgress>();
    is_clone::<khora_io::asset::PackProgress>();
    let _ = khora_io::asset::REGISTRY_DIR;
    let _ = khora_io::asset::REGISTRY_FILE;
    let _ = type_name::<khora_io::asset::decoders::audio::SymphoniaDecoder>();
    let _ = type_name::<khora_io::asset::decoders::SymphoniaDecoder>();
    let _ = type_name::<khora_io::asset::audio::SymphoniaDecoder>();
    let _ = type_name::<khora_io::asset::SymphoniaDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::audio::SymphoniaDecoder>,
        PhantomData::<khora_io::asset::SymphoniaDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::decoders::SymphoniaDecoder>,
        PhantomData::<khora_io::asset::SymphoniaDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::audio::SymphoniaDecoder>,
        PhantomData::<khora_io::asset::SymphoniaDecoder>,
    );
    let _ = khora_io::asset::SymphoniaDecoder::new;
    is_default::<khora_io::asset::SymphoniaDecoder>();
    is_asset_decoder_sound_data::<khora_io::asset::SymphoniaDecoder>();
    let _ = type_name::<khora_io::asset::decoders::audio::WavDecoder>();
    let _ = type_name::<khora_io::asset::decoders::WavDecoder>();
    let _ = type_name::<khora_io::asset::audio::WavDecoder>();
    let _ = type_name::<khora_io::asset::WavDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::audio::WavDecoder>,
        PhantomData::<khora_io::asset::WavDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::decoders::WavDecoder>,
        PhantomData::<khora_io::asset::WavDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::audio::WavDecoder>,
        PhantomData::<khora_io::asset::WavDecoder>,
    );
    let _ = khora_io::asset::WavDecoder::new;
    is_default::<khora_io::asset::WavDecoder>();
    is_asset_decoder_sound_data::<khora_io::asset::WavDecoder>();
    let _ = khora_io::asset::kind_for_extension as fn(&str) -> Option<khora_core::asset::AssetKind>;
    let _ = khora_io::asset::refuse_kinds_named_like_extensions as fn();
    let _ = khora_io::asset::kind_of_path
        as fn(&std::path::Path) -> Option<khora_core::asset::AssetKind>;
    let _ = type_name::<khora_io::asset::decoders::font::FontDecoder>();
    let _ = type_name::<khora_io::asset::decoders::FontDecoder>();
    let _ = type_name::<khora_io::asset::font::FontDecoder>();
    let _ = type_name::<khora_io::asset::FontDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::FontDecoder>,
        PhantomData::<khora_io::asset::decoders::font::FontDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::font::FontDecoder>,
        PhantomData::<khora_io::asset::decoders::font::FontDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::FontDecoder>,
        PhantomData::<khora_io::asset::decoders::font::FontDecoder>,
    );
    is_clone::<khora_io::asset::decoders::font::FontDecoder>();
    is_default::<khora_io::asset::decoders::font::FontDecoder>();
    is_asset_decoder_font::<khora_io::asset::decoders::font::FontDecoder>();
    let _ = type_name::<khora_io::asset::decoders::material::MaterialDecoder>();
    let _ = type_name::<khora_io::asset::decoders::MaterialDecoder>();
    let _ = type_name::<khora_io::asset::material::MaterialDecoder>();
    let _ = type_name::<khora_io::asset::MaterialDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::MaterialDecoder>,
        PhantomData::<khora_io::asset::decoders::material::MaterialDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::material::MaterialDecoder>,
        PhantomData::<khora_io::asset::decoders::material::MaterialDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::MaterialDecoder>,
        PhantomData::<khora_io::asset::decoders::material::MaterialDecoder>,
    );
    is_clone::<khora_io::asset::decoders::material::MaterialDecoder>();
    is_default::<khora_io::asset::decoders::material::MaterialDecoder>();
    is_asset_decoder_box_dyn_material::<khora_io::asset::decoders::material::MaterialDecoder>();
    let _ = khora_io::asset::decoders::material::decode_material;
    let _ = khora_io::asset::decoders::decode_material;
    let _ = khora_io::asset::material::decode_material;
    let _ = khora_io::asset::decode_material;
    same_item(
        &khora_io::asset::decoders::decode_material,
        &khora_io::asset::decoders::material::decode_material,
    );
    same_item(
        &khora_io::asset::material::decode_material,
        &khora_io::asset::decoders::material::decode_material,
    );
    same_item(
        &khora_io::asset::decode_material,
        &khora_io::asset::decoders::material::decode_material,
    );
    let _ = type_name::<khora_io::asset::decoders::mesh::FileSystemResolver>();
    let _ = type_name::<khora_io::asset::decoders::FileSystemResolver>();
    let _ = type_name::<khora_io::asset::mesh::FileSystemResolver>();
    let _ = type_name::<khora_io::asset::FileSystemResolver>();
    same_type(
        PhantomData::<khora_io::asset::decoders::FileSystemResolver>,
        PhantomData::<khora_io::asset::decoders::mesh::FileSystemResolver>,
    );
    same_type(
        PhantomData::<khora_io::asset::mesh::FileSystemResolver>,
        PhantomData::<khora_io::asset::decoders::mesh::FileSystemResolver>,
    );
    same_type(
        PhantomData::<khora_io::asset::FileSystemResolver>,
        PhantomData::<khora_io::asset::decoders::mesh::FileSystemResolver>,
    );
    let _: fn(&'static std::path::Path) -> khora_io::asset::decoders::mesh::FileSystemResolver =
        khora_io::asset::decoders::mesh::FileSystemResolver::new;
    is_gltf_resource_resolver::<khora_io::asset::decoders::mesh::FileSystemResolver>();
    // trait `khora_io::asset::decoders::mesh::GltfResourceResolver`: see `gltf_resource_resolver_trait_items`
    // trait `khora_io::asset::decoders::GltfResourceResolver`: see `gltf_resource_resolver_trait_items`
    // trait `khora_io::asset::mesh::GltfResourceResolver`: see `gltf_resource_resolver_trait_items`
    // trait `khora_io::asset::GltfResourceResolver`: see `gltf_resource_resolver_trait_items`
    let _ = type_name::<khora_io::asset::decoders::mesh::NoOpResourceResolver>();
    let _ = type_name::<khora_io::asset::decoders::NoOpResourceResolver>();
    let _ = type_name::<khora_io::asset::mesh::NoOpResourceResolver>();
    let _ = type_name::<khora_io::asset::NoOpResourceResolver>();
    same_type(
        PhantomData::<khora_io::asset::decoders::NoOpResourceResolver>,
        PhantomData::<khora_io::asset::decoders::mesh::NoOpResourceResolver>,
    );
    same_type(
        PhantomData::<khora_io::asset::mesh::NoOpResourceResolver>,
        PhantomData::<khora_io::asset::decoders::mesh::NoOpResourceResolver>,
    );
    same_type(
        PhantomData::<khora_io::asset::NoOpResourceResolver>,
        PhantomData::<khora_io::asset::decoders::mesh::NoOpResourceResolver>,
    );
    is_gltf_resource_resolver::<khora_io::asset::decoders::mesh::NoOpResourceResolver>();
    let _ = type_name::<khora_io::asset::decoders::script::ScriptDecoder>();
    let _ = type_name::<khora_io::asset::decoders::ScriptDecoder>();
    let _ = type_name::<khora_io::asset::script::ScriptDecoder>();
    let _ = type_name::<khora_io::asset::ScriptDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::ScriptDecoder>,
        PhantomData::<khora_io::asset::decoders::script::ScriptDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::script::ScriptDecoder>,
        PhantomData::<khora_io::asset::decoders::script::ScriptDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::ScriptDecoder>,
        PhantomData::<khora_io::asset::decoders::script::ScriptDecoder>,
    );
    is_clone::<khora_io::asset::decoders::script::ScriptDecoder>();
    is_default::<khora_io::asset::decoders::script::ScriptDecoder>();
    is_asset_decoder_script_module::<khora_io::asset::decoders::script::ScriptDecoder>();
    let _ = type_name::<khora_io::asset::decoders::shader::ShaderDecoder>();
    let _ = type_name::<khora_io::asset::decoders::ShaderDecoder>();
    let _ = type_name::<khora_io::asset::shader::ShaderDecoder>();
    let _ = type_name::<khora_io::asset::ShaderDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::ShaderDecoder>,
        PhantomData::<khora_io::asset::decoders::shader::ShaderDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::shader::ShaderDecoder>,
        PhantomData::<khora_io::asset::decoders::shader::ShaderDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::ShaderDecoder>,
        PhantomData::<khora_io::asset::decoders::shader::ShaderDecoder>,
    );
    is_clone::<khora_io::asset::decoders::shader::ShaderDecoder>();
    is_default::<khora_io::asset::decoders::shader::ShaderDecoder>();
    is_asset_decoder_cpu_shader_source::<khora_io::asset::decoders::shader::ShaderDecoder>();
    let _ = type_name::<khora_io::asset::decoders::texture::TextureDecoder>();
    let _ = type_name::<khora_io::asset::decoders::TextureDecoder>();
    let _ = type_name::<khora_io::asset::texture::TextureDecoder>();
    let _ = type_name::<khora_io::asset::TextureDecoder>();
    same_type(
        PhantomData::<khora_io::asset::decoders::TextureDecoder>,
        PhantomData::<khora_io::asset::decoders::texture::TextureDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::texture::TextureDecoder>,
        PhantomData::<khora_io::asset::decoders::texture::TextureDecoder>,
    );
    same_type(
        PhantomData::<khora_io::asset::TextureDecoder>,
        PhantomData::<khora_io::asset::decoders::texture::TextureDecoder>,
    );
    is_clone::<khora_io::asset::decoders::texture::TextureDecoder>();
    is_default::<khora_io::asset::decoders::texture::TextureDecoder>();
    is_asset_decoder_cpu_texture::<khora_io::asset::decoders::texture::TextureDecoder>();
    let _ = khora_io::asset::extract_dependencies;
    let _ = khora_io::asset::dependency_reader;
    let _ = |none: std::iter::Empty<&khora_io::asset::DecoderRegistration>| {
        khora_io::asset::check_decoder_registrations(none)
    };
    let _ = khora_io::asset::should_skip_file;
}

#[test]
fn module_script_compile_paths_still_resolve() {
    let _ = type_name::<khora_io::script::compile::DiskLoader>();
    let _: fn(std::path::PathBuf) -> khora_io::script::compile::DiskLoader =
        khora_io::script::compile::DiskLoader::new;
    is_debug::<khora_io::script::compile::DiskLoader>();
    is_clone::<khora_io::script::compile::DiskLoader>();
    is_source_loader::<khora_io::script::compile::DiskLoader>();
}

#[test]
fn module_script_hot_reload_paths_still_resolve() {
    let _ = khora_io::script::hot_reload::module_names;
}

#[test]
fn module_script_project_compiler_paths_resolve() {
    fn is_script_compiler<T: khora_script::toolchain::ScriptCompiler>() {}
    let _ = type_name::<khora_io::script::project_compiler::ProjectCompiler>();
    let _: fn(&khora_core::Runtime) -> khora_io::script::project_compiler::ProjectCompiler =
        khora_io::script::project_compiler::ProjectCompiler::from_runtime;
    is_script_compiler::<khora_io::script::project_compiler::ProjectCompiler>();
}

#[test]
fn module_script_layout_paths_still_resolve() {
    let _: &str = khora_io::script::layout::SCRIPT_DIR;
    let _: fn(&str) -> bool = khora_io::script::layout::is_script_file;
    let _: for<'a> fn(&'a str) -> Option<&'a str> = khora_io::script::layout::module_of;
    let _: fn(&std::path::Path) -> Option<std::path::PathBuf> =
        khora_io::script::layout::script_dir;
    let _: fn(&std::path::Path) -> Vec<String> = khora_io::script::layout::misplaced;
}

#[test]
fn module_script_mounted_paths_still_resolve() {
    let _ = type_name::<khora_io::script::mounted::MountedScripts>();
    is_debug::<khora_io::script::mounted::MountedScripts>();
    is_default::<khora_io::script::mounted::MountedScripts>();
    let _ = |mounted: &khora_io::script::mounted::MountedScripts| {
        mounted.record(std::path::Path::new("assets"), Vec::<String>::new())
    };
    let _ = khora_io::script::mounted::MountedScripts::forget;
    let _ = khora_io::script::mounted::MountedScripts::record_module;
    let _ = khora_io::script::mounted::MountedScripts::forget_module;
    let _ = khora_io::script::mounted::MountedScripts::modules_of;
    let _ = khora_io::script::mounted::MountedScripts::others;
}

#[test]
fn module_script_declared_relayout_paths_still_resolve() {
    use khora_io::script::declared_relayout::DeclaredRelayout;
    let _ = type_name::<DeclaredRelayout>();
    let _ = declared_relayout_fields as fn(&DeclaredRelayout);
    is_debug::<DeclaredRelayout>();
    is_clone::<DeclaredRelayout>();
    let _: fn(&DeclaredRelayout) -> Vec<khora_core::problems::Problem> = DeclaredRelayout::problems;
    let _: fn(&DeclaredRelayout) = DeclaredRelayout::log;
}

#[test]
fn module_script_problems_paths_still_resolve() {
    let _: fn(&str) -> khora_core::problems::Problem =
        khora_io::script::problems::misplaced_problem;
    let _: fn(&khora_core::problems::Problems, &std::path::Path) =
        khora_io::script::problems::report_misplaced;
}

#[test]
fn module_script_mirror_paths_still_resolve() {
    let _ = khora_io::script::mirror::MIRROR_MODULE;
    let _ = type_name::<khora_io::script::mirror::PreludeLoader<khora_script::MemoryLoader>>();
    let _ = <khora_io::script::mirror::PreludeLoader<khora_script::MemoryLoader>>::new;
    let _ = <khora_io::script::mirror::PreludeLoader<khora_script::MemoryLoader>>::inner;
    is_debug::<khora_io::script::mirror::PreludeLoader<khora_script::MemoryLoader>>();
    is_clone::<khora_io::script::mirror::PreludeLoader<khora_script::MemoryLoader>>();
    is_source_loader::<khora_io::script::mirror::PreludeLoader<khora_script::MemoryLoader>>();
    let _ = khora_io::script::mirror::mirror_source;
}

#[test]
fn module_serialization_paths_still_resolve() {
    let _ = khora_io::serialization::CURRENT_SCENE_VERSION;
    let _ = type_name::<khora_io::serialization::SerializationService>();
    let _ = khora_io::serialization::SerializationService::new;
    let _ = khora_io::serialization::SerializationService::save_world;
    let _ = khora_io::serialization::SerializationService::load_world;
    let _ = khora_io::serialization::SerializationService::replace_world;
    let _ = khora_io::serialization::SerializationService::save_game;
    let _ = khora_io::serialization::SerializationService::load_game;
    let _ = khora_io::serialization::SerializationService::saved_level;
    is_default::<khora_io::serialization::SerializationService>();
    let _ = type_name::<khora_io::serialization::SerializationServiceError>();
    let _ = serialization_service_error_variants
        as fn(&khora_io::serialization::SerializationServiceError);
    is_debug::<khora_io::serialization::SerializationServiceError>();
    let _ = type_name::<khora_io::game_saves::SaveEnd>();
    let _ = save_end_variants as fn(&khora_io::game_saves::SaveEnd);
    is_clone::<khora_io::game_saves::SaveEnd>();
    is_partial_eq::<khora_io::game_saves::SaveEnd>();
    let _ = type_name::<khora_io::game_saves::GameSaveOutcome>();
    is_send_sync_static::<khora_io::game_saves::GameSaveHub>();
    let _ = khora_io::game_saves::GameSaveHub::new;
    let _: fn(
        khora_io::game_saves::GameSaveHub,
        std::sync::Arc<khora_io::zones::ZoneHub>,
    ) -> khora_io::game_saves::GameSaveHub = khora_io::game_saves::GameSaveHub::with_zones;
    let _ = khora_io::game_saves::GameSaveHub::file;
    let _ = khora_io::game_saves::GameSaveHub::take_outcome;
    let _ = khora_io::game_saves::GameSaveHub::is_pending;
    let _ = khora_io::game_saves::GameSaveHub::finish;
    let _: fn(&mut khora_core::Runtime) = khora_io::game_saves::install_game_saving;
}

#[test]
fn every_path_to_a_save_on_the_disk_is_public() {
    use khora_io::serialization::SerializationServiceError;
    use std::path::{Path, PathBuf};
    let _: fn(&Path) -> Result<khora_core::scene::SceneFile, SerializationServiceError> =
        khora_io::game_saves::read_save;
    let _: fn(&Path, &khora_core::scene::SceneFile) -> Result<(), SerializationServiceError> =
        khora_io::game_saves::write_save;
    let _ = save_unreadable_variants as fn(&khora_io::game_saves::SaveUnreadable);
    is_debug::<khora_io::game_saves::SaveUnreadable>();
    let _: &dyn std::error::Error = &khora_io::game_saves::SaveUnreadable::NoSave(String::new());
    let _: fn(&Path, &[u8]) -> std::io::Result<()> = khora_io::fs::write_keeping_former;
    let _: fn(&Path) -> PathBuf = khora_io::fs::former_of;
    let _: fn(khora_io::trust::FileKind, khora_io::trust::Trust) -> u64 = khora_io::trust::size_cap;
    let _ = khora_io::trust::FileKind::Save;
    let _: fn(&khora_io::zones::ZoneHub) -> &khora_data::scene::SaveSections =
        khora_io::zones::ZoneHub::sections;
}

#[test]
fn every_checkpoint_path_is_public() {
    is_send_sync_static::<khora_io::checkpoints::CheckpointHub>();
    let _ = khora_io::checkpoints::CheckpointHub::new;
    let _ = khora_io::checkpoints::CheckpointHub::configure;
    let _ = khora_io::checkpoints::CheckpointHub::lay;
    let _ = khora_io::checkpoints::CheckpointHub::go_back;
    let _ = khora_io::checkpoints::CheckpointHub::keep;
    let _: fn(&khora_io::checkpoints::CheckpointHub, &mut khora_data::ecs::World) =
        khora_io::checkpoints::CheckpointHub::forget_all;
    let _ = khora_io::checkpoints::CheckpointHub::laid;
    let _ = khora_io::checkpoints::CheckpointHub::first_laid;
    let _ = |x: &khora_io::checkpoints::Checkpoint<'_>| {
        let _ = (&x.photo, &x.stamps);
    };
    let _ = khora_io::checkpoints::CheckpointHub::is_returning;
    let _: fn(&mut khora_core::Runtime) = khora_io::checkpoints::install_checkpoints;
    let khora_io::checkpoints::CheckpointConfig { max_laid } =
        khora_io::checkpoints::CheckpointConfig::default();
    let _: usize = max_laid;
    is_copy::<khora_io::checkpoints::CheckpointConfig>();
    is_eq::<khora_io::checkpoints::CheckpointConfig>();
    is_debug::<khora_io::checkpoints::CheckpointConfig>();
    let _ = checkpoint_refused_variants as fn(&khora_io::checkpoints::CheckpointRefused);
    is_copy::<khora_io::checkpoints::CheckpointRefused>();
    is_eq::<khora_io::checkpoints::CheckpointRefused>();
    is_debug::<khora_io::checkpoints::CheckpointRefused>();
    let _: &dyn std::error::Error =
        &khora_io::checkpoints::CheckpointRefused::TooMany { max: max_laid };
}

#[test]
fn every_zone_path_is_public() {
    is_send_sync_static::<khora_io::zones::ZoneHub>();
    is_default::<khora_io::zones::ZoneHub>();
    let _: fn(&khora_io::zones::ZoneHub) -> Vec<khora_io::zones::ZoneState> =
        khora_io::zones::ZoneHub::states;
    let _ = |x: &khora_io::zones::ZoneState| {
        let _ = (&x.zone, &x.level, &x.stage);
    };
    is_clone::<khora_io::zones::ZoneState>();
    is_eq::<khora_io::zones::ZoneState>();
    is_debug::<khora_io::zones::ZoneState>();
    let _ = zone_stage_variants as fn(&khora_io::zones::ZoneStage);
    is_clone::<khora_io::zones::ZoneStage>();
    is_eq::<khora_io::zones::ZoneStage>();
    is_debug::<khora_io::zones::ZoneStage>();
    let _ = zone_refused_variants as fn(&khora_io::zones::ZoneRefused);
    is_copy::<khora_io::zones::ZoneRefused>();
    is_eq::<khora_io::zones::ZoneRefused>();
    is_debug::<khora_io::zones::ZoneRefused>();
    let _: &dyn std::error::Error = &khora_io::zones::ZoneRefused::NoLevels;
    is_send_sync_static::<khora_io::scene_loads::SceneLoadHub>();
    let _ = khora_io::scene_loads::SceneLoadHub::new;
    let _ = khora_io::scene_loads::SceneLoadHub::zones;
    let _ = khora_io::scene_loads::SceneLoadHub::open_zone;
    let _ = khora_io::scene_loads::SceneLoadHub::close_zone;
    let _ = khora_io::scene_loads::SceneLoadHub::load_game;
    let _ = khora_io::scene_loads::SceneLoadHub::save_game;
    let _: fn(&khora_io::scene_loads::SceneLoadHub, &mut khora_data::ecs::World) =
        khora_io::scene_loads::SceneLoadHub::land_here;
    let _ = khora_io::checkpoints::CheckpointHub::with_zones;
    let _ = khora_io::levels::AssetLevels::new;
    let _: fn(
        &khora_io::levels::AssetLevels,
        khora_core::asset::AssetUUID,
    ) -> Result<Vec<u8>, String> = khora_io::levels::LevelSource::level;
    is_send_sync_static::<std::sync::Arc<dyn khora_io::levels::LevelSource>>();
    let _: std::marker::PhantomData<dyn khora_data::scene::LevelSource> =
        std::marker::PhantomData::<dyn khora_io::levels::LevelSource>;
    let _: khora_data::scene::NoLevels = khora_io::levels::NoLevels;
}

#[test]
fn module_shader_hot_reload_paths_still_resolve() {
    let _ = khora_io::systems::shader_hot_reload::logical_name_for_shader_path;
}

#[test]
fn module_asset_index_paths_still_resolve() {
    let _ = type_name::<khora_io::asset::AssetIndex>();
    let _ = khora_io::asset::AssetIndex::new;
    let _ = khora_io::asset::AssetIndex::get_metadata;
    let _ = khora_io::asset::AssetIndex::uuid_at;
    let _ = khora_io::asset::AssetIndex::iter_all;
    let _ = khora_io::asset::AssetIndex::external_file;
    let _ = khora_io::asset::AssetIndex::external_files;
    let _ = khora_io::asset::AssetIndex::asset_count;
    is_debug::<khora_io::asset::AssetIndex>();
}

// ---------------------------------------------------------------------------
// Paths other crates of the workspace spell today (`crates/`, `examples/`,
// `xtask/`; brace imports expanded). The trailing comment names
// the users. Items, modules and enum variants are imported;
// associated items are named in the test below.
// ---------------------------------------------------------------------------

#[allow(unused_imports)]
mod paths_used_by_other_crates {
    use khora_io::asset::decoders::audio::SymphoniaDecoder as _; // khora-sdk
    use khora_io::asset::decoders::TextureDecoder as _; // khora-agents
    use khora_io::asset::AssetChangeEvent as _; // khora-sdk
    use khora_io::asset::AssetChangeKind as _; // khora-sdk
    use khora_io::asset::AssetDecoder as _; // khora-agents
    use khora_io::asset::AssetIdRegistry as _; // khora-sdk
    use khora_io::asset::AssetIo as _; // khora-sdk
    use khora_io::asset::AssetService as _; // khora-agents, khora-sdk
    use khora_io::asset::AssetWatcher as _; // khora-sdk
    use khora_io::asset::AssetWriter as _; // khora-sdk
    use khora_io::asset::FileLoader as _; // khora-sdk
    use khora_io::asset::FileSystemResolver as _; // khora-sdk
    use khora_io::asset::IndexBuilder as _; // khora-sdk
    use khora_io::asset::MeshDispatcher as _; // khora-sdk
    use khora_io::asset::PackBuilder as _; // khora-sdk
    use khora_io::asset::PackHeader as _; // khora-agents, khora-sdk
    use khora_io::asset::PackLoader as _; // khora-agents, khora-sdk, xtask
    use khora_io::asset::PackManifest as _; // khora-sdk
    use khora_io::asset::PackOutput as _; // khora-sdk
    use khora_io::asset::PackProgress as _; // khora-sdk
    use khora_io::asset::SymphoniaDecoder as _; // khora-sdk
    use khora_io::asset::PACK_FORMAT_VERSION as _; // khora-sdk
    use khora_io::asset::PACK_HEADER_SIZE as _; // khora-sdk
    use khora_io::asset::PACK_MAGIC as _; // khora-sdk
    use khora_io::script::compile::DiskLoader as _; // khora-agents
    use khora_io::script::hot_reload::module_names as _; // khora-sdk
    use khora_io::script::layout::is_script_file as _; // khora-sdk
    use khora_io::script::layout::module_of as _; // khora-sdk
    use khora_io::script::layout::SCRIPT_DIR as _; // khora-sdk
    use khora_io::script::project_compiler::ProjectCompiler as _; // khora-agents, khora-sdk
    use khora_io::serialization::SerializationService as _; // khora-sdk
}

/// Where a refusal was decided is a `TrustLayer` — the file, the decoder, the
/// pack or the content — at `khora_io::trust`, and a refusal names it; the
/// name `Layer` stays with the agent's layer trait
/// (`khora_core::agent::Layer`).
#[test]
fn where_a_refusal_was_decided_has_a_name_of_its_own() {
    use khora_io::trust::TrustLayer;
    fn is_hash<T: std::hash::Hash>() {}
    fn trust_layer_variants(x: &TrustLayer) {
        match x {
            TrustLayer::File => {}
            TrustLayer::Decoder => {}
            TrustLayer::Pack => {}
            TrustLayer::Content => {}
        }
    }
    fn refusal_layer(x: &khora_io::trust::SecurityRefusal) -> &TrustLayer {
        &x.layer
    }
    let _ = type_name::<TrustLayer>();
    let _ = trust_layer_variants as fn(&TrustLayer);
    let _ = refusal_layer as fn(&khora_io::trust::SecurityRefusal) -> &TrustLayer;
    is_debug::<TrustLayer>();
    is_clone::<TrustLayer>();
    is_copy::<TrustLayer>();
    is_partial_eq::<TrustLayer>();
    is_eq::<TrustLayer>();
    is_hash::<TrustLayer>();
    is_serialize::<TrustLayer>();
    is_deserialize_owned::<TrustLayer>();
}
