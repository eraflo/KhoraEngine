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

//! Compile-level guard over `khora_data`'s public surface.
//!
//! Every `pub` item reachable through a `pub` path of the crate is named here at
//! its full path: the crate-root re-exports, each `pub mod`, the glob re-exports
//! of the private modules (`ecs::{world, query, page, registry, entity, ...}`),
//! their types, free functions, constants, type aliases, public fields, enum
//! variants, inherent `pub` methods, trait items, and derived trait impls. A
//! reorganisation that moves code between files must keep every one of these
//! paths valid, so this file stops compiling the moment one disappears.
//!
//! Re-exports are also checked for *identity*: a `pub use` that starts pointing
//! at a different item with the same name is a compile error (`same_type` for
//! types, `same_item` for functions, bound forwarding for traits).
//!
//! The last test spells, exactly, the paths other crates of the workspace import
//! today. Nothing is constructed; the tests only have to type-check.

use std::any::type_name;
use std::marker::PhantomData;

use khora_core::asset::{Material, NoLocalSource};
use khora_core::renderer::api::gpu_scene::Mesh;

/// Compiles only when both arguments name the same type.
fn same_type<T: ?Sized>(_: PhantomData<T>, _: PhantomData<T>) {}

/// Compiles only when both references point at the same item (two distinct
/// `fn` items never share a type, and `&fn-item` does not coerce).
fn same_item<T>(_: &T, _: &T) {}

fn is_send<T: Send>() {}
fn is_sync<T: Sync>() {}
fn is_clone<T: Clone>() {}
fn is_copy<T: Copy>() {}
fn is_debug<T: std::fmt::Debug + ?Sized>() {}
fn is_default<T: Default>() {}
fn is_eq<T: Eq + ?Sized>() {}
fn is_partial_eq<T: PartialEq + ?Sized>() {}
fn is_hash<T: std::hash::Hash + ?Sized>() {}
fn is_display<T: std::fmt::Display + ?Sized>() {}
fn is_error<T: std::error::Error + ?Sized>() {}
fn is_component<T: khora_data::ecs::component::Component>() {}
fn is_ui_layout_view<T: khora_core::ui::UiLayoutView>() {}

// ---------------------------------------------------------------------------
// Every `pub mod`, including the ones that only hold `inventory`
// registrations and export nothing else.
// ---------------------------------------------------------------------------

#[allow(unused_imports)]
mod every_pub_mod {
    use khora_data::assets as _;
    use khora_data::assets::eviction as _;
    use khora_data::ecs as _;
    use khora_data::ecs::component as _;
    use khora_data::ecs::layout as _;
    use khora_data::ecs::maintenance as _;
    use khora_data::ecs::soa as _;
    use khora_data::ecs::system as _;
    use khora_data::ecs::systems as _;
    use khora_data::ecs::systems::asset_eviction as _;
    use khora_data::ecs::systems::audio_playback_writeback as _;
    use khora_data::ecs::systems::behavior_writeback as _;
    use khora_data::ecs::systems::capture_previous_transform as _;
    use khora_data::ecs::systems::collision_dispatch as _;
    use khora_data::ecs::systems::collision_to_script as _;
    use khora_data::ecs::systems::ecs_maintenance as _;
    use khora_data::ecs::systems::ensure_global_transform as _;
    use khora_data::ecs::systems::ibl_bake as _;
    use khora_data::ecs::systems::input_map_update as _;
    use khora_data::ecs::systems::physics_debug_extraction as _;
    use khora_data::ecs::systems::physics_world_writeback as _;
    use khora_data::ecs::systems::script_commands as _;
    use khora_data::ecs::systems::transform_propagation as _;
    use khora_data::flow as _;
    use khora_data::flow::audio as _;
    use khora_data::flow::physics as _;
    use khora_data::flow::render as _;
    use khora_data::flow::script as _;
    use khora_data::flow::shadow as _;
    use khora_data::flow::ui as _;
    use khora_data::gpu as _;
    use khora_data::gpu::ibl as _;
    use khora_data::physics as _;
    use khora_data::physics::collision as _;
    use khora_data::render as _;
    use khora_data::scene as _;
    use khora_data::scene::component_registration as _;
    use khora_data::scene::material_registration as _;
    use khora_data::scene::record as _;
    use khora_data::scene::shape as _;
    use khora_data::scene::sheet as _;
    use khora_data::scene::zone as _;
    use khora_data::ui as _;
    use khora_data::ui::components as _;
    use khora_data::ui::image_atlas as _;
    use khora_data::ui::layout_view as _;
}

// ---------------------------------------------------------------------------
// Public fields (read through a reference) and enum variants (matched
// exhaustively). Nothing is constructed.
// ---------------------------------------------------------------------------

fn sound_data_fields(x: &khora_data::assets::SoundData) {
    let _ = (&x.samples, &x.channels, &x.sample_rate);
}

fn layout_recommendation_variants(x: &khora_data::ecs::layout::LayoutRecommendation) {
    match x {
        khora_data::ecs::layout::LayoutRecommendation::KeepSoa => {}
        khora_data::ecs::layout::LayoutRecommendation::SimdFieldSoa => {}
        khora_data::ecs::layout::LayoutRecommendation::HotColdSplit => {}
    }
}

fn layout_advisor_fields(x: &khora_data::ecs::layout::LayoutAdvisor) {
    let _ = (&x.fat_bytes, &x.large_batch_rows);
}

fn tick_phase_variants(x: &khora_data::ecs::system::TickPhase) {
    match x {
        khora_data::ecs::system::TickPhase::Boundary => {}
        khora_data::ecs::system::TickPhase::PreSimulation => {}
        khora_data::ecs::system::TickPhase::PostSimulation => {}
        khora_data::ecs::system::TickPhase::PreExtract => {}
        khora_data::ecs::system::TickPhase::Maintenance => {}
    }
}

fn data_system_registration_fields(x: &khora_data::ecs::system::DataSystemRegistration) {
    let _ = (
        &x.name,
        &x.phase,
        &x.run,
        &x.order_hint,
        &x.runs_after,
        &x.role,
    );
}

fn entity_problem_fields(x: &khora_data::ecs::EntityProblem) {
    let _: &khora_core::ecs::entity::EntityId = &x.entity;
    let _: &&'static str = &x.component;
    let _: &khora_core::problems::ProblemSeverity = &x.severity;
    let _: &String = &x.message;
}

fn entity_check_registration_fields(x: &khora_data::ecs::EntityCheckRegistration) {
    let _: &&'static str = &x.name;
    let _: &fn(&khora_data::ecs::World) -> Vec<khora_data::ecs::EntityProblem> = &x.check;
}

fn apply_error_variants(x: &khora_data::ecs::systems::script_commands::ApplyError) {
    match x {
        khora_data::ecs::systems::script_commands::ApplyError::NoSuchEntity(..) => {}
        khora_data::ecs::systems::script_commands::ApplyError::NoTransform(..) => {}
        khora_data::ecs::systems::script_commands::ApplyError::NotAttached { .. } => {}
        khora_data::ecs::systems::script_commands::ApplyError::AlreadyAttached { .. } => {}
        khora_data::ecs::systems::script_commands::ApplyError::UnknownComponent(..) => {}
        khora_data::ecs::systems::script_commands::ApplyError::Stamp { stamp, reason } => {
            let _: (&khora_core::asset::AssetUUID, &String) = (stamp, reason);
        }
        khora_data::ecs::systems::script_commands::ApplyError::WouldCycle { .. } => {}
        khora_data::ecs::systems::script_commands::ApplyError::Rejected { .. } => {}
    }
}

fn query_mode_variants(x: &khora_data::ecs::QueryMode) {
    match x {
        khora_data::ecs::QueryMode::Native => {}
        khora_data::ecs::QueryMode::Transversal => {}
        khora_data::ecs::QueryMode::EntityScan => {}
    }
}

fn playback_state_fields(x: &khora_data::ecs::PlaybackState) {
    let _ = (&x.sound, &x.cursor, &x.ended);
}

fn audio_source_fields(x: &khora_data::ecs::AudioSource) {
    let _ = (&x.sound, &x.volume, &x.looping, &x.autoplay, &x.priority);
}

fn projection_type_variants(x: &khora_data::ecs::ProjectionType) {
    match x {
        khora_data::ecs::ProjectionType::Perspective { .. } => {}
        khora_data::ecs::ProjectionType::Orthographic { .. } => {}
    }
}

fn camera_fields(x: &khora_data::ecs::Camera) {
    let _ = (&x.projection, &x.z_near, &x.z_far, &x.is_active);
}

fn children_fields(x: &khora_data::ecs::Children) {
    let _ = (&x.0,);
}

fn global_transform_fields(x: &khora_data::ecs::GlobalTransform) {
    let _ = (&x.0,);
}

fn light_fields(x: &khora_data::ecs::Light) {
    let _ = (&x.light_type, &x.enabled);
}

fn asset_ref_variants(x: &khora_data::ecs::AssetRef<Mesh>) {
    match x {
        khora_data::ecs::AssetRef::Asset(..) => {}
        khora_data::ecs::AssetRef::Local(..) => {}
        khora_data::ecs::AssetRef::Made(..) => {}
    }
}

fn asset_reference_registration_fields(x: &khora_data::assets::AssetReferenceRegistration) {
    let _ = (&x.holder, &x.scan);
}

fn reference_scan_variants(x: &khora_data::assets::ReferenceScan) {
    match x {
        khora_data::assets::ReferenceScan::Component {
            key,
            names_assets,
            scan,
            scan_page,
            scan_changed,
            read_changed,
        } => {
            let _ = (
                key,
                names_assets,
                scan,
                scan_page,
                scan_changed,
                read_changed,
            );
        }
        khora_data::assets::ReferenceScan::Resource {
            scan,
            scan_building,
        } => {
            let _ = (scan, scan_building);
        }
    }
}

fn asset_references_items<T: khora_data::assets::AssetReferences>() {
    let _ = T::references;
    let _ = T::references_building;
}

fn local_source_registration_fields(x: &khora_data::assets::LocalSourceRegistration) {
    let _ = (&x.kind, &x.variant, &x.read, &x.traced, &x.publish);
}

fn asset_value_registration_fields(x: &khora_data::assets::AssetValueRegistration) {
    let _ = (
        &x.kind,
        &x.value,
        &x.holds,
        &x.insert,
        &x.remove,
        &x.stored,
        &x.follow,
        &x.stored_dependencies,
        &x.dependencies_of,
        &x.shed,
        &x.is_shed,
        &x.restore,
    );
}

fn saved_local_source_items<A, S: khora_data::assets::SavedLocalSource<A>>() {
    let _ = S::HAS_VALUES;
    let _ = S::to_payload;
    let _ = S::from_payload;
    let _ = S::to_positional;
    let _ = S::from_positional;
    let _ = S::traced;
    let _ = S::to_json;
    let _ = S::from_json;
}

fn material_registration_fields(x: &khora_data::scene::MaterialRegistration) {
    let _ = (
        &x.type_name,
        &x.to_record,
        &x.stage,
        &x.to_positional,
        &x.from_positional,
        &x.traced,
        &x.create_default,
        &x.serialize_json,
        &x.deserialize_json,
    );
}

fn name_fields(x: &khora_data::ecs::Name) {
    let _ = (&x.0,);
}

fn parent_fields(x: &khora_data::ecs::Parent) {
    let _ = (&x.0,);
}

fn body_motion_fields(x: &khora_data::ecs::BodyMotion) {
    let _ = (&x.linear, &x.angular, &x.asleep);
}

fn collider_fields(x: &khora_data::ecs::Collider) {
    let _ = (
        &x.handle,
        &x.shape,
        &x.friction,
        &x.restitution,
        &x.is_sensor,
    );
}

fn kinematic_character_controller_fields(x: &khora_data::ecs::KinematicCharacterController) {
    let _ = (
        &x.desired_translation,
        &x.offset,
        &x.max_slope_climb_angle,
        &x.min_slope_slide_angle,
        &x.autostep_height,
        &x.autostep_min_width,
        &x.autostep_enabled,
        &x.is_grounded,
    );
}

fn physics_debug_data_fields(x: &khora_data::ecs::PhysicsDebugData) {
    let _ = (&x.vertices, &x.indices, &x.enabled);
}

fn rigid_body_fields(x: &khora_data::ecs::RigidBody) {
    let _ = (
        &x.handle,
        &x.body_type,
        &x.mass,
        &x.ccd_enabled,
        &x.initial_velocity,
        &x.initial_angular_velocity,
    );
}

fn script_arrival_fields(x: &khora_data::flow::ScriptArrival) {
    let _ = (&x.fields, &x.observed);
}

fn save_record_fields(x: &khora_data::scene::SaveRecord) {
    let khora_data::scene::SaveRecord {
        level,
        over,
        sheet,
        imprints,
        outlines,
    } = x;
    let _: &Option<khora_core::asset::AssetUUID> = level;
    let _: &Option<khora_data::scene::Digest> = over;
    let _: &khora_data::scene::Sheet = sheet;
    let _: &Vec<khora_data::scene::ImprintRecord> = imprints;
    let _: &Vec<khora_data::scene::Outline> = outlines;
}

fn outline_fields(x: &khora_data::scene::Outline) {
    let khora_data::scene::Outline {
        root,
        bearers,
        traveller,
    } = x;
    let _: &khora_core::ecs::PersistentId = root;
    let _: (&Vec<khora_core::ecs::PersistentId>, &Option<String>) = (bearers, traveller);
}

fn imprint_record_fields(x: &khora_data::scene::ImprintRecord) {
    let khora_data::scene::ImprintRecord { root, stamp, sheet } = x;
    let _: &khora_core::ecs::PersistentId = root;
    let _: (&khora_core::asset::AssetUUID, &khora_data::scene::Sheet) = (stamp, sheet);
}

fn scene_file_read_error_save_variants(x: &khora_data::scene::SceneFileReadError) {
    match x {
        khora_data::scene::SceneFileReadError::NotAScene => {}
        khora_data::scene::SceneFileReadError::NotASave => {}
        khora_data::scene::SceneFileReadError::Damaged(sheet) => {
            let _: &Option<khora_data::scene::SheetKey> = sheet;
        }
        khora_data::scene::SceneFileReadError::DamagedSection(name) => {
            let _: &String = name;
        }
        _ => {}
    }
}

fn simulated_transform_fields(x: &khora_data::ecs::SimulatedTransform) {
    let _ = (&x.0,);
}

fn tag_fields(x: &khora_data::ecs::Tag) {
    let _ = (&x.0,);
}

fn transform_fields(x: &khora_data::ecs::Transform) {
    let _ = (&x.translation, &x.rotation, &x.scale);
}

fn page_index_fields(x: &khora_data::ecs::PageIndex) {
    let _ = (&x.page_id, &x.row_index);
}

fn semantic_domain_variants(x: &khora_data::ecs::SemanticDomain) {
    match x {
        khora_data::ecs::SemanticDomain::Spatial => {}
        khora_data::ecs::SemanticDomain::Render => {}
        khora_data::ecs::SemanticDomain::Audio => {}
        khora_data::ecs::SemanticDomain::Physics => {}
        khora_data::ecs::SemanticDomain::Ui => {}
        khora_data::ecs::SemanticDomain::Script => {}
    }
}

fn component_provenance_variants(x: &khora_data::ecs::ComponentProvenance) {
    match x {
        khora_data::ecs::ComponentProvenance::Authored => {}
        khora_data::ecs::ComponentProvenance::ToolAuthored => {}
        khora_data::ecs::ComponentProvenance::Derived => {}
        khora_data::ecs::ComponentProvenance::Runtime => {}
    }
}

fn layout_policy_variants(x: &khora_data::ecs::LayoutPolicy) {
    match x {
        khora_data::ecs::LayoutPolicy::Soa => {}
        khora_data::ecs::LayoutPolicy::AoSoA { .. } => {}
    }
}

fn access_counters_fields(x: &khora_data::ecs::AccessCounters) {
    let _ = (&x.query_count, &x.rows_scanned);
}

fn component_domain_registration_fields(x: &khora_data::ecs::ComponentDomainRegistration) {
    let _ = (&x.register,);
}

fn rust_identity_fields(x: &khora_data::ecs::RustIdentity) {
    let _ = (&x.type_id, &x.path);
}

fn component_vtable_fields(x: &khora_data::ecs::ComponentVTable) {
    let _ = (
        &x.key,
        &x.name,
        &x.rust,
        &x.domain,
        &x.layout,
        &x.provenance,
        &x.columns,
    );
}

fn component_key_variants(x: &khora_data::ecs::ComponentKey) {
    match x {
        khora_data::ecs::ComponentKey::Rust(type_id) => {
            let _: &std::any::TypeId = type_id;
        }
        khora_data::ecs::ComponentKey::Declared(hash) => {
            let _: &u128 = hash;
        }
    }
}

fn column_ops_trait_items<O: khora_data::ecs::ColumnOps + ?Sized>() {
    let _ = O::create_column;
    let _ = O::copy_row;
    let _ = O::size_bytes;
    let _ = O::packed;
    let _ = O::write_rows;
}

fn column_write_report_fields(x: &khora_data::ecs::ColumnWriteReport) {
    let _: (&usize, &usize, &usize) = (&x.written, &x.missing, &x.refused);
}

fn apply_report_fields(x: &khora_data::ecs::systems::script_commands::ApplyReport) {
    let _: (&usize, &usize, &usize) = (&x.applied, &x.rows_written, &x.rows_skipped);
}

fn field_kind_variants(x: &khora_data::ecs::FieldKind) {
    match x {
        khora_data::ecs::FieldKind::Bool => {}
        khora_data::ecs::FieldKind::Int => {}
        khora_data::ecs::FieldKind::Float => {}
        khora_data::ecs::FieldKind::Vec2 => {}
        khora_data::ecs::FieldKind::Vec3 => {}
        khora_data::ecs::FieldKind::Vec4 => {}
        khora_data::ecs::FieldKind::Quat => {}
        khora_data::ecs::FieldKind::Color => {}
        khora_data::ecs::FieldKind::Entity => {}
        khora_data::ecs::FieldKind::Value => {}
    }
}

fn packed_field_fields(x: &khora_data::ecs::PackedField) {
    let _ = (&x.name, &x.kind, &x.default);
}

fn field_error_fields(x: &khora_data::ecs::FieldError) {
    let _ = (&x.field, &x.expected, &x.found);
}

fn runtime_component_decl_fields(x: &khora_data::ecs::RuntimeComponentDecl) {
    let _ = (&x.name, &x.domain, &x.provenance, &x.layout);
}

fn behavior_component_fields(x: &khora_data::ecs::BehaviorComponent<'_>) {
    let _ = (&x.key, &x.module, &x.name);
}

fn relayout_report_fields(x: &khora_data::ecs::RelayoutReport) {
    let _ = (&x.component, &x.dropped, &x.defaulted, &x.lost);
}

fn wiped_sheet_fields(x: &khora_data::ecs::WipedSheet) {
    let _: (
        &khora_data::ecs::SheetId,
        &Vec<khora_data::ecs::RelayoutReport>,
    ) = (&x.sheet, &x.relaid);
}

fn lost_value_fields(x: &khora_data::ecs::LostValue) {
    let _ = (&x.entity, &x.field, &x.was, &x.now, &x.cause);
}

fn register_error_variants(x: &khora_data::ecs::RegisterError) {
    match x {
        khora_data::ecs::RegisterError::NameTaken { name } => {
            let _: &String = name;
        }
        khora_data::ecs::RegisterError::AlreadyRegistered { name, key } => {
            let _: (&String, &khora_data::ecs::ComponentKey) = (name, key);
        }
        khora_data::ecs::RegisterError::DuplicateName {
            name,
            first,
            second,
        } => {
            let _: (&String, &String, &String) = (name, first, second);
        }
        khora_data::ecs::RegisterError::DomainConflict {
            name,
            existing,
            requested,
        } => {
            let _: (
                &String,
                &khora_data::ecs::SemanticDomain,
                &khora_data::ecs::SemanticDomain,
            ) = (name, existing, requested);
        }
        khora_data::ecs::RegisterError::NotRuntime { name } => {
            let _: &String = name;
        }
        khora_data::ecs::RegisterError::KeyCollision { name, other } => {
            let _: (&String, &String) = (name, other);
        }
        khora_data::ecs::RegisterError::Unknown(key) => {
            let _: &khora_data::ecs::ComponentKey = key;
        }
    }
}

fn row_error_variants(x: &khora_data::ecs::RowError) {
    match x {
        khora_data::ecs::RowError::NoSuchEntity(entity) => {
            let _: &khora_core::ecs::entity::EntityId = entity;
        }
        khora_data::ecs::RowError::Unknown(key) => {
            let _: &khora_data::ecs::ComponentKey = key;
        }
        khora_data::ecs::RowError::AlreadyAttached => {}
        khora_data::ecs::RowError::Field(error) => {
            let _: &khora_data::ecs::FieldError = error;
        }
        khora_data::ecs::RowError::UnknownField { field } => {
            let _: &String = field;
        }
        khora_data::ecs::RowError::NotFields { found } => {
            let _: &String = found;
        }
    }
}

fn add_component_error_variants(x: &khora_data::ecs::AddComponentError) {
    match x {
        khora_data::ecs::AddComponentError::EntityNotFound => {}
        khora_data::ecs::AddComponentError::ComponentNotRegistered => {}
        khora_data::ecs::AddComponentError::ComponentAlreadyExists => {}
    }
}

fn remove_component_error_variants(x: &khora_data::ecs::RemoveComponentError) {
    match x {
        khora_data::ecs::RemoveComponentError::EntityNotFound => {}
        khora_data::ecs::RemoveComponentError::ComponentNotRegistered => {}
        khora_data::ecs::RemoveComponentError::ComponentNotPresent => {}
    }
}

fn spawn_error_variants(x: &khora_data::ecs::SpawnError) {
    match x {
        khora_data::ecs::SpawnError::ComponentNotRegistered { component } => {
            let _: &&'static str = component;
        }
        khora_data::ecs::SpawnError::ComponentNamedTwice { component } => {
            let _: &&'static str = component;
        }
    }
}

fn audio_source_snapshot_fields(x: &khora_data::flow::audio::AudioSourceSnapshot) {
    let _ = (
        &x.entity,
        &x.handle,
        &x.sound,
        &x.position,
        &x.volume,
        &x.looping,
        &x.autoplay,
        &x.state,
    );
}

fn audio_playback_update_fields(x: &khora_data::flow::audio::AudioPlaybackUpdate) {
    let _ = (&x.entity, &x.new_state);
}

fn audio_playback_writeback_fields(x: &khora_data::flow::audio::AudioPlaybackWriteback) {
    let _ = (&x.updates,);
}

fn audio_view_fields(x: &khora_data::flow::audio::AudioView) {
    let _ = (
        &x.source_count,
        &x.listener_position,
        &x.listener_transform,
        &x.sources,
    );
}

fn physics_view_fields(x: &khora_data::flow::physics::PhysicsView) {
    let _ = (&x.active_bodies, &x.stashed_bodies, &x.camera_anchor);
}

fn physics_step_result_fields(x: &khora_data::flow::physics::PhysicsStepResult) {
    let _ = (&x.dt,);
}

fn script_program_fields(x: &khora_data::flow::script::ScriptProgram) {
    let _ = (&x.module, &x.behavior);
}

fn script_instance_fields(x: &khora_data::flow::script::ScriptInstance) {
    let _ = (
        &x.entity,
        &x.program,
        &x.arrival,
        &x.translation,
        &x.rotation,
        &x.scale,
    );
}

fn script_view_fields(x: &khora_data::flow::script::ScriptView) {
    let _ = (&x.delta_seconds, &x.programs, &x.instances, &x.input);
}

fn shadow_matrices_variants(x: &khora_data::flow::shadow::ShadowMatrices) {
    match x {
        khora_data::flow::shadow::ShadowMatrices::Single(..) => {}
        khora_data::flow::shadow::ShadowMatrices::Cube(..) => {}
    }
}

fn shadow_view_fields(x: &khora_data::flow::shadow::ShadowView) {
    let _ = (&x.light_count, &x.matrices);
}

fn selection_fields(x: &khora_data::flow::Selection) {
    let _ = (&x.entities,);
}

fn flow_registration_fields(x: &khora_data::flow::FlowRegistration) {
    let _ = (&x.name, &x.domain, &x.role, &x.run);
}

fn environment_map_fields(x: &khora_data::gpu::ibl::EnvironmentMap) {
    let _ = (&x.texture,);
}

fn collision_pair_fields(x: &khora_data::physics::collision::CollisionPair) {
    let _ = (&x.entity_a, &x.entity_b);
}

fn collision_pairs_fields(x: &khora_data::physics::collision::CollisionPairs) {
    let _ = (&x.pairs,);
}

fn gizmo_pass_slot_fields(x: &khora_data::render::GizmoPassSlot) {
    let _ = (&x.0,);
}

fn grid_pass_slot_fields(x: &khora_data::render::GridPassSlot) {
    let _ = (&x.0,);
}

fn wireframe_pass_slot_fields(x: &khora_data::render::WireframePassSlot) {
    let _ = (&x.0,);
}

fn pass_contribution_fields(x: &khora_data::render::PassContribution) {
    let _ = (&x.descriptor, &x.command_buffer);
}

fn pass_descriptor_fields(x: &khora_data::render::PassDescriptor) {
    let _ = (&x.name, &x.reads, &x.writes);
}

fn resource_id_variants(x: &khora_data::render::ResourceId) {
    match x {
        khora_data::render::ResourceId::Color => {}
        khora_data::render::ResourceId::Depth => {}
        khora_data::render::ResourceId::ShadowAtlas => {}
        khora_data::render::ResourceId::Custom(..) => {}
    }
}

fn scene_pass_slot_fields(x: &khora_data::render::ScenePassSlot) {
    let _ = (&x.0,);
}

fn skybox_pass_slot_fields(x: &khora_data::render::SkyboxPassSlot) {
    let _ = (&x.0,);
}

fn transparent_pass_slot_fields(x: &khora_data::render::TransparentPassSlot) {
    let _ = (&x.0,);
}

fn ui_pass_slot_fields(x: &khora_data::render::UiPassSlot) {
    let _ = (&x.0,);
}

fn gizmo_frame_fields(x: &khora_data::render::GizmoFrame) {
    let _ = (&x.lines,);
}

fn grid_config_fields(x: &khora_data::render::GridConfig) {
    let _ = (&x.enabled,);
}

fn wireframe_config_fields(x: &khora_data::render::WireframeConfig) {
    let _ = (&x.enabled, &x.line_color, &x.line_width);
}

fn extracted_light_fields(x: &khora_data::render::ExtractedLight) {
    let _ = (
        &x.light_type,
        &x.position,
        &x.direction,
        &x.shadow_view_proj,
        &x.shadow_atlas_index,
    );
}

fn extracted_mesh_fields(x: &khora_data::render::ExtractedMesh) {
    let _ = (&x.transform, &x.mesh, &x.material, &x.mirrored);
}

fn extracted_view_fields(x: &khora_data::render::ExtractedView) {
    let _ = (&x.view_proj, &x.position);
}

fn render_world_fields(x: &khora_data::render::RenderWorld) {
    let _ = (&x.meshes, &x.lights, &x.views);
}

fn component_registration_fields(
    x: &khora_data::scene::component_registration::ComponentRegistration,
) {
    let _ = (
        &x.type_id,
        &x.shape,
        &x.type_name,
        &x.provenance,
        &x.formerly,
        &x.resumable,
        &x.resumes,
        &x.column_to_record,
        &x.stage,
        &x.traced,
        &x.column_to_snapshot,
        &x.stage_snapshot,
        &x.create_default,
        &x.to_json,
        &x.from_json,
        &x.remove,
        &x.merge,
    );
}

fn component_shape_variants(x: &khora_data::scene::shape::ComponentShape) {
    match x {
        khora_data::scene::shape::ComponentShape::Fields(..) => {}
        khora_data::scene::shape::ComponentShape::Opaque => {}
    }
}

fn field_schema_fields(x: &khora_data::scene::shape::FieldSchema) {
    let _ = (&x.name, &x.ty);
}

fn ui_node_fields(x: &khora_data::ui::components::UiNode) {
    let _ = (
        &x.width,
        &x.height,
        &x.min_width,
        &x.min_height,
        &x.max_width,
        &x.max_height,
        &x.padding,
        &x.margin,
        &x.flex_direction,
        &x.flex_grow,
        &x.flex_shrink,
    );
}

fn ui_transform_fields(x: &khora_data::ui::components::UiTransform) {
    let _ = (&x.pos, &x.size, &x.z_index);
}

fn ui_style_fields(x: &khora_data::ui::components::UiStyle) {
    let _ = (
        &x.background_color,
        &x.border_radius,
        &x.border_color,
        &x.border_width,
        &x.texture_id,
    );
}

fn ui_color_fields(x: &khora_data::ui::components::UiColor) {
    let _ = (&x.0,);
}

fn ui_image_fields(x: &khora_data::ui::components::UiImage) {
    let _ = (&x.texture,);
}

fn ui_border_fields(x: &khora_data::ui::components::UiBorder) {
    let _ = (&x.width, &x.color, &x.radius);
}

fn ui_interaction_state_variants(x: &khora_data::ui::components::UiInteractionState) {
    match x {
        khora_data::ui::components::UiInteractionState::Normal => {}
        khora_data::ui::components::UiInteractionState::Hovered => {}
        khora_data::ui::components::UiInteractionState::Pressed => {}
        khora_data::ui::components::UiInteractionState::Focused => {}
    }
}

fn ui_interaction_fields(x: &khora_data::ui::components::UiInteraction) {
    let _ = (&x.state, &x.focusable, &x.blocks_input);
}

fn ui_text_fields(x: &khora_data::ui::components::UiText) {
    let _ = (&x.content, &x.font, &x.size, &x.color);
}

fn extracted_ui_node_fields(x: &khora_data::ui::ExtractedUiNode) {
    let _ = (&x.pos, &x.size, &x.color, &x.border, &x.image, &x.z_index);
}

fn extracted_ui_text_fields(x: &khora_data::ui::ExtractedUiText) {
    let _ = (&x.pos, &x.color, &x.z_index, &x.font, &x.size_px, &x.glyphs);
}

fn ui_scene_fields(x: &khora_data::ui::UiScene) {
    let _ = (&x.nodes, &x.texts);
}

// ---------------------------------------------------------------------------
// Trait items, named through a generic parameter so no implementor is needed.
// A re-exported trait is checked for identity by forwarding a bound both ways.
// ---------------------------------------------------------------------------

fn component_trait_items<T: khora_data::ecs::component::Component>() {
    let _ = T::make_column;
    let _ = T::push_into_column;
    let _ = T::copy_row_between;
    let _ = T::clone_from_column;
    let _ = T::set_in_column;
}

fn component_trait_identity<T: khora_data::ecs::Component>() {
    component_trait_items::<T>();
}

fn component_trait_identity_rev<T: khora_data::ecs::component::Component>() {
    component_trait_identity::<T>();
}

fn soa_layout_trait_items<S: khora_data::ecs::soa::SoaLayout>() {
    let _ = S::FIELD_COUNT;
    let _ = S::FIELD_NAMES;
    let _ = S::scatter_push;
    let _ = S::scatter_set;
    let _ = S::gather;
}

fn soa_layout_trait_identity<S: khora_data::ecs::SoaLayout>() {
    soa_layout_trait_items::<S>();
}

fn soa_layout_trait_identity_rev<S: khora_data::ecs::soa::SoaLayout>() {
    soa_layout_trait_identity::<S>();
}

fn component_bundle_trait_items<B: khora_data::ecs::ComponentBundle>() {
    let _ = B::type_ids;
    let _ = B::unregistered;
    let _ = B::repeated;
    let _ = B::push_into;
}

fn any_vec_trait_items<V: khora_data::ecs::AnyVec + ?Sized>() {
    let _ = V::as_any;
    let _ = V::as_any_mut;
    let _ = V::swap_remove_any;
}

fn world_query_trait_items<Q: khora_data::ecs::WorldQuery>() {
    let _ = type_name::<Q::Item<'static>>();
    let _ = Q::type_ids;
    let _ = Q::without_type_ids;
    let _ = Q::optional_type_ids;
    let _ = Q::mutable_type_ids;
    let _ = Q::fetch;
    let _ = Q::fetch_from_world;
}

fn flow_trait_items<F: khora_data::flow::Flow>() {
    let _ = type_name::<F::View>();
    let _ = F::DOMAIN;
    let _ = F::NAME;
    let _ = F::select;
    let _ = F::project;
    let _ = F::cache_key;
}

// ---------------------------------------------------------------------------
// Methods taking `impl Trait` cannot be named as a bare path; calling them from
// a never-run function checks them instead.
// ---------------------------------------------------------------------------

fn methods_taking_impl_into(tag: &mut khora_data::ecs::Tag) {
    let _ = khora_data::ecs::Name::new("");
    let _ = tag.insert("");
}

fn world_for_each_soa_column_mut<S: khora_data::ecs::soa::SoaLayout>(
    world: &mut khora_data::ecs::World,
) {
    world.for_each_soa_column_mut::<S>(|_: &mut khora_data::ecs::soa::FieldSoaColumn<S>| {});
}

// ---------------------------------------------------------------------------
// A field-SoA probe, so the items generic over `SoaLayout` can be instantiated.
// Its impls are never exercised at run time here (`derive_paths.rs` does that).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct ProbeSoa {
    x: f32,
}

impl khora_data::ecs::component::Component for ProbeSoa {}

impl khora_data::ecs::soa::SoaLayout for ProbeSoa {
    const FIELD_COUNT: usize = 1;
    const FIELD_NAMES: &'static [&'static str] = &["x"];
    fn scatter_push(&self, fields: &mut [Vec<f32>]) {
        fields[0].push(self.x);
    }
    fn scatter_set(&self, fields: &mut [Vec<f32>], row: usize) {
        fields[0][row] = self.x;
    }
    fn gather(fields: &[Vec<f32>], row: usize) -> Self {
        Self { x: fields[0][row] }
    }
}

// ---------------------------------------------------------------------------
// `register_flow!` probe: a flow of this test crate, registered through the
// exported macro (whose body spells `$crate::ecs::World`, `$crate::flow::Flow`,
// `$crate::flow::run_flow_cached` and `$crate::flow::FlowRegistration`).
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ProbeFlow;

impl khora_data::flow::Flow for ProbeFlow {
    type View = ();
    const DOMAIN: khora_data::ecs::SemanticDomain = khora_data::ecs::SemanticDomain::Ui;
    const NAME: &'static str = "public_paths_probe_flow";
    const ROLE: khora_data::ecs::Role = khora_data::ecs::Role::Upkeep;

    fn project(
        &self,
        _world: &khora_data::ecs::World,
        _sel: &khora_data::flow::Selection,
        _runtime: &khora_core::Runtime,
    ) {
    }
}

khora_data::register_flow!(ProbeFlow);

/// Items generic over a field-SoA component: no `khora_data` type opts into
/// `#[component(layout = "soa")]`, so they are named through a parameter.
fn soa_generic<S: khora_data::ecs::soa::SoaLayout + std::fmt::Debug>() {
    let _ = type_name::<khora_data::ecs::soa::FieldSoaColumn<S>>();
    let _ = type_name::<khora_data::ecs::FieldSoaColumn<S>>();
    same_type(
        PhantomData::<khora_data::ecs::FieldSoaColumn<S>>,
        PhantomData::<khora_data::ecs::soa::FieldSoaColumn<S>>,
    );
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::new;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::len;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::is_empty;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::push;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::get;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::set;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::field;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::field_mut;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::fields;
    let _ = khora_data::ecs::soa::FieldSoaColumn::<S>::fields_mut;
    is_debug::<khora_data::ecs::soa::FieldSoaColumn<S>>();
    is_default::<khora_data::ecs::soa::FieldSoaColumn<S>>();
    let _ = type_name::<khora_data::ecs::Soa<S>>();
}

#[test]
fn module_assets_paths_still_resolve() {
    let _ = type_name::<khora_data::assets::SoundData>();
    let _ = sound_data_fields as fn(&khora_data::assets::SoundData);
    let _ = type_name::<khora_data::assets::AssetValueRegistration>();
    let _ = asset_value_registration_fields as fn(&khora_data::assets::AssetValueRegistration);
    let _ = khora_data::assets::AssetValueRegistration::of::<khora_data::assets::SoundData>;
    let _ = khora_data::assets::AssetValueRegistration::of_kind;
    let _ = khora_data::assets::AssetValueRegistration::of_value;
    let _ = type_name::<khora_data::assets::InsertFn>();
    let _ = type_name::<khora_data::assets::RestoreFn>();
    let _ = type_name::<khora_data::assets::CpuReaderRegistration>();
    let _ = |x: &khora_data::assets::CpuReaderRegistration| (x.name, x.kind, x.wanted);
    let _ = khora_data::assets::CpuReaderRegistration::of::<khora_data::assets::SoundData>;
    let _ = khora_data::assets::CpuReaderRegistration::readers_of;
    let _ = type_name::<khora_data::assets::Restores>();
    let _ = khora_data::assets::Restores::request;
    let _ = khora_data::assets::Restores::take;
    is_debug::<khora_data::assets::Restores>();
    is_default::<khora_data::assets::Restores>();
    let _ = type_name::<khora_data::assets::NamedSet>();
    let _ = khora_data::assets::NamedSet::scan;
    let _ = khora_data::assets::NamedSet::names;
    let _ = type_name::<khora_data::assets::NamedIndex>();
    let _ = khora_data::assets::NamedIndex::refresh;
    let _ = khora_data::assets::NamedIndex::named;
    let _ = khora_data::assets::NamedIndex::pages_recounted;
    is_default::<khora_data::assets::NamedIndex>();
    let _ = type_name::<khora_data::assets::SharedNamedIndex>();
    let _ = khora_data::assets::SharedNamedIndex::named;
    is_default::<khora_data::assets::SharedNamedIndex>();
    let _ = type_name::<khora_data::assets::AssetPins>();
    let _ = khora_data::assets::AssetPins::pin;
    let _ = khora_data::assets::AssetPins::unpin;
    let _ = khora_data::assets::AssetPins::pinned;
    is_debug::<khora_data::assets::AssetPins>();
    is_default::<khora_data::assets::AssetPins>();
    let followed = khora_data::assets::Followed::default();
    let _ = (&followed.dependencies, &followed.gone, &followed.resynced);
    let _ = type_name::<khora_data::assets::LocalSourceRegistration>();
    let _ = local_source_registration_fields as fn(&khora_data::assets::LocalSourceRegistration);
    let _ = khora_data::assets::LocalSourceRegistration::named;
    let _ = khora_data::assets::LocalSourceRegistration::all;
    let _: khora_data::assets::ReadLocalFn = (khora_data::assets::LocalSourceRegistration::of::<
        khora_core::renderer::api::gpu_scene::Mesh,
        khora_core::asset::ProceduralMesh,
    >())
    .read;
    let _: khora_data::assets::PublishLocalFn = (khora_data::assets::LocalSourceRegistration::of::<
        khora_core::renderer::api::gpu_scene::Mesh,
        khora_core::asset::ProceduralMesh,
    >())
    .publish;
    let _ = |none: std::iter::Empty<&khora_data::assets::LocalSourceRegistration>| {
        khora_data::assets::check_local_sources(none)
    };
    let _ = |none: std::iter::Empty<&khora_data::assets::LocalSourceRegistration>| {
        khora_data::assets::check_local_source_shapes(none)
    };
    let _ = type_name::<khora_data::assets::AssetReferenceRegistration>();
    let _ =
        asset_reference_registration_fields as fn(&khora_data::assets::AssetReferenceRegistration);
    let _ = khora_data::assets::AssetReferenceRegistration::component::<
        khora_data::ecs::AssetRef<Mesh>,
    >;
    let _ = khora_data::assets::AssetReferenceRegistration::resource::<
        khora_data::gpu::ibl::EnvironmentMap,
    >;
    let _ = khora_data::assets::AssetReferenceRegistration::holders;
    let _ = khora_data::assets::AssetReferenceRegistration::holds_references;
    let _ = type_name::<khora_data::assets::ReferenceScan>();
    let _ = reference_scan_variants as fn(&khora_data::assets::ReferenceScan);
    asset_references_items::<khora_data::ecs::AssetRef<Mesh>>();
    asset_references_items::<Option<khora_data::ecs::AssetRef<Mesh>>>();
    asset_references_items::<Vec<khora_data::ecs::AssetRef<Mesh>>>();
    asset_references_items::<khora_data::gpu::ibl::EnvironmentMap>();
    let _ = khora_data::assets::declared_references;
    let _ = khora_data::assets::declared_references_changed;
    saved_local_source_items::<Mesh, khora_core::asset::ProceduralMesh>();
    saved_local_source_items::<Box<dyn Material>, khora_core::asset::InlineMaterial>();
    saved_local_source_items::<Mesh, NoLocalSource>();
    let _ = type_name::<khora_data::scene::StampAsset>();
    let _ = type_name::<khora_data::scene::stamp::StampAsset>();
    is_clone::<khora_data::scene::StampAsset>();
    is_debug::<khora_data::scene::StampAsset>();
    is_clone::<khora_data::assets::SoundData>();
    is_debug::<khora_data::assets::SoundData>();
    is_default::<khora_data::assets::SoundData>();
    let _ = type_name::<khora_data::assets::Assets<khora_data::assets::SoundData>>();
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::new;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::insert;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::get;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::contains;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::remove;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::keys;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::len;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::is_empty;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::writes;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::shed;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::is_shed;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::knows;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::shed_keys;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::restore;
    is_clone::<khora_data::assets::Assets<khora_data::assets::SoundData>>();
    is_default::<khora_data::assets::Assets<khora_data::assets::SoundData>>();
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::with_arrivals_kept;
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::arrivals;
    let _: usize = khora_data::assets::ARRIVALS_KEPT;
    let _ = type_name::<khora_data::assets::Arrival>();
    is_copy::<khora_data::assets::Arrival>();
    is_debug::<khora_data::assets::Arrival>();
    is_eq::<khora_data::assets::Arrival>();
    let _ = |a: khora_data::assets::Arrival| (a.uuid, a.kind);
    let _ = [
        khora_data::assets::ArrivalKind::Landed,
        khora_data::assets::ArrivalKind::Replaced,
        khora_data::assets::ArrivalKind::Gone,
        khora_data::assets::ArrivalKind::Shed,
        khora_data::assets::ArrivalKind::Restored,
    ];
    is_copy::<khora_data::assets::ArrivalKind>();
    is_debug::<khora_data::assets::ArrivalKind>();
    is_eq::<khora_data::assets::ArrivalKind>();
    let _ = khora_data::assets::ArrivalsRead::Since(Vec::new());
    let _ = khora_data::assets::ArrivalsRead::Resync;
    is_debug::<khora_data::assets::ArrivalsRead>();
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::changes;
    is_debug::<khora_data::assets::AssetChanges<khora_data::assets::SoundData>>();
    let _ = |c: khora_data::assets::AssetChanges<khora_data::assets::SoundData>| {
        (c.arrived, c.gone, c.resynced)
    };
    let _ = type_name::<khora_data::assets::AssetStore>();
    let _ = type_name::<khora_data::AssetStore>();
    same_type(
        PhantomData::<khora_data::AssetStore>,
        PhantomData::<khora_data::assets::AssetStore>,
    );
    let _ = khora_data::assets::AssetStore::new;
    let _ = khora_data::assets::AssetStore::store::<khora_data::assets::SoundData>;
    let _ = khora_data::assets::AssetStore::is_same;
    let _ = khora_data::assets::AssetStore::insert_boxed::<khora_data::assets::SoundData>;
    is_clone::<khora_data::assets::AssetStore>();
    is_default::<khora_data::assets::AssetStore>();
}

#[test]
fn module_ecs_paths_still_resolve() {
    const _: khora_data::ecs::ComponentKey = khora_data::ecs::ComponentKey::named("Pinned");

    component_trait_items::<khora_data::ecs::Transform>();
    component_trait_identity::<khora_data::ecs::Transform>();
    component_trait_identity_rev::<khora_data::ecs::Transform>();
    let _ = type_name::<khora_data::ecs::layout::Ucb1>();
    let _ = khora_data::ecs::layout::Ucb1::DEFAULT_EXPLORATION;
    let _ = khora_data::ecs::layout::Ucb1::new;
    let _ = khora_data::ecs::layout::Ucb1::with_exploration;
    let _ = khora_data::ecs::layout::Ucb1::arm_count;
    let _ = khora_data::ecs::layout::Ucb1::pulls;
    let _ = khora_data::ecs::layout::Ucb1::select;
    let _ = khora_data::ecs::layout::Ucb1::record;
    let _ = khora_data::ecs::layout::Ucb1::best_arm;
    let _ = khora_data::ecs::layout::Ucb1::mean_reward;
    is_clone::<khora_data::ecs::layout::Ucb1>();
    is_debug::<khora_data::ecs::layout::Ucb1>();
    let _ = type_name::<khora_data::ecs::layout::SlidingWindowUcb1>();
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::new;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::with_exploration;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::arm_count;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::samples;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::select;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::record;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::best_arm;
    let _ = khora_data::ecs::layout::SlidingWindowUcb1::mean_reward;
    is_clone::<khora_data::ecs::layout::SlidingWindowUcb1>();
    is_debug::<khora_data::ecs::layout::SlidingWindowUcb1>();
    let _ = khora_data::ecs::layout::net_reward;
    let _ = khora_data::ecs::layout::should_switch;
    let _ = type_name::<khora_data::ecs::layout::DecayCounter>();
    let _ = khora_data::ecs::layout::DecayCounter::new;
    let _ = khora_data::ecs::layout::DecayCounter::add;
    let _ = khora_data::ecs::layout::DecayCounter::tick;
    let _ = khora_data::ecs::layout::DecayCounter::value;
    is_clone::<khora_data::ecs::layout::DecayCounter>();
    is_copy::<khora_data::ecs::layout::DecayCounter>();
    is_debug::<khora_data::ecs::layout::DecayCounter>();
    let _ = type_name::<khora_data::ecs::layout::LayoutRecommendation>();
    let _ = layout_recommendation_variants as fn(&khora_data::ecs::layout::LayoutRecommendation);
    let _ = khora_data::ecs::layout::LayoutRecommendation::reason;
    is_clone::<khora_data::ecs::layout::LayoutRecommendation>();
    is_copy::<khora_data::ecs::layout::LayoutRecommendation>();
    is_debug::<khora_data::ecs::layout::LayoutRecommendation>();
    is_eq::<khora_data::ecs::layout::LayoutRecommendation>();
    is_partial_eq::<khora_data::ecs::layout::LayoutRecommendation>();
    let _ = type_name::<khora_data::ecs::layout::LayoutAdvisor>();
    let _ = layout_advisor_fields as fn(&khora_data::ecs::layout::LayoutAdvisor);
    let _ = khora_data::ecs::layout::LayoutAdvisor::recommend;
    is_clone::<khora_data::ecs::layout::LayoutAdvisor>();
    is_copy::<khora_data::ecs::layout::LayoutAdvisor>();
    is_debug::<khora_data::ecs::layout::LayoutAdvisor>();
    is_default::<khora_data::ecs::layout::LayoutAdvisor>();
    let _ = type_name::<khora_data::ecs::maintenance::EcsMaintenance>();
    let _ = type_name::<khora_data::ecs::EcsMaintenance>();
    same_type(
        PhantomData::<khora_data::ecs::EcsMaintenance>,
        PhantomData::<khora_data::ecs::maintenance::EcsMaintenance>,
    );
    let _ = khora_data::ecs::maintenance::EcsMaintenance::new;
    let _ = khora_data::ecs::maintenance::EcsMaintenance::with_budget;
    let _ = khora_data::ecs::maintenance::EcsMaintenance::tick;
    let _ = khora_data::ecs::maintenance::EcsMaintenance::last_compacted_count;
    let _ = khora_data::ecs::maintenance::EcsMaintenance::max_per_frame;
    is_default::<khora_data::ecs::maintenance::EcsMaintenance>();
    soa_generic::<ProbeSoa>();
    soa_layout_trait_identity_rev::<ProbeSoa>();
    let _ = world_for_each_soa_column_mut::<ProbeSoa> as fn(&mut khora_data::ecs::World);
    let _ = type_name::<khora_data::ecs::system::TickPhase>();
    let _ = type_name::<khora_data::ecs::TickPhase>();
    same_type(
        PhantomData::<khora_data::ecs::TickPhase>,
        PhantomData::<khora_data::ecs::system::TickPhase>,
    );
    let _ = tick_phase_variants as fn(&khora_data::ecs::system::TickPhase);
    is_clone::<khora_data::ecs::system::TickPhase>();
    is_copy::<khora_data::ecs::system::TickPhase>();
    is_debug::<khora_data::ecs::system::TickPhase>();
    is_eq::<khora_data::ecs::system::TickPhase>();
    is_hash::<khora_data::ecs::system::TickPhase>();
    is_partial_eq::<khora_data::ecs::system::TickPhase>();
    let _ = type_name::<khora_data::ecs::system::DataSystemRegistration>();
    let _ = type_name::<khora_data::ecs::DataSystemRegistration>();
    same_type(
        PhantomData::<khora_data::ecs::DataSystemRegistration>,
        PhantomData::<khora_data::ecs::system::DataSystemRegistration>,
    );
    let _ = data_system_registration_fields as fn(&khora_data::ecs::system::DataSystemRegistration);
    let _ = khora_data::ecs::systems::collision_to_script::TOUCHED;
    let _ = khora_data::ecs::systems::collision_to_script::SEPARATED;
    let _ = type_name::<khora_data::ecs::systems::script_commands::ApplyError>();
    let _ = apply_error_variants as fn(&khora_data::ecs::systems::script_commands::ApplyError);
    is_clone::<khora_data::ecs::systems::script_commands::ApplyError>();
    is_debug::<khora_data::ecs::systems::script_commands::ApplyError>();
    is_display::<khora_data::ecs::systems::script_commands::ApplyError>();
    is_eq::<khora_data::ecs::systems::script_commands::ApplyError>();
    is_partial_eq::<khora_data::ecs::systems::script_commands::ApplyError>();
    let _ = khora_data::ecs::systems::script_commands::apply_all;
    let _ = khora_data::ecs::systems::script_commands::apply_all_reporting;
    let _ = type_name::<khora_data::ecs::systems::script_commands::ApplyReport>();
    let _ = apply_report_fields as fn(&khora_data::ecs::systems::script_commands::ApplyReport);
    is_clone::<khora_data::ecs::systems::script_commands::ApplyReport>();
    is_debug::<khora_data::ecs::systems::script_commands::ApplyReport>();
    is_eq::<khora_data::ecs::systems::script_commands::ApplyReport>();
    is_partial_eq::<khora_data::ecs::systems::script_commands::ApplyReport>();
    let _ = khora_data::ecs::systems::transform_propagation::transform_propagation_system;
    let _ = khora_data::ecs::systems::transform_propagation_system;
    same_item(
        &khora_data::ecs::systems::transform_propagation_system,
        &khora_data::ecs::systems::transform_propagation::transform_propagation_system,
    );
    let _ = type_name::<khora_data::ecs::DomainBitset>();
    let _ = khora_data::ecs::DomainBitset::new;
    let _ = khora_data::ecs::DomainBitset::set;
    let _ = khora_data::ecs::DomainBitset::clear;
    let _ = khora_data::ecs::DomainBitset::get_block;
    let _ = khora_data::ecs::DomainBitset::is_set;
    let _ = khora_data::ecs::DomainBitset::intersect;
    is_clone::<khora_data::ecs::DomainBitset>();
    is_debug::<khora_data::ecs::DomainBitset>();
    is_default::<khora_data::ecs::DomainBitset>();
    component_bundle_trait_items::<khora_data::ecs::Transform>();
    component_bundle_trait_items::<(khora_data::ecs::Transform, khora_data::ecs::Name)>();
    let _ = type_name::<khora_data::ecs::QueryMode>();
    let _ = query_mode_variants as fn(&khora_data::ecs::QueryMode);
    is_clone::<khora_data::ecs::QueryMode>();
    is_copy::<khora_data::ecs::QueryMode>();
    is_debug::<khora_data::ecs::QueryMode>();
    is_eq::<khora_data::ecs::QueryMode>();
    is_partial_eq::<khora_data::ecs::QueryMode>();
    let _ = khora_data::ecs::entities_with_all_tags;
    let _ = khora_data::ecs::entities_with_any_tag;
    let _ = khora_data::ecs::entities_with_tag;
    let _ = type_name::<khora_data::ecs::AudioListener>();
    is_clone::<khora_data::ecs::AudioListener>();
    is_component::<khora_data::ecs::AudioListener>();
    is_copy::<khora_data::ecs::AudioListener>();
    is_debug::<khora_data::ecs::AudioListener>();
    is_default::<khora_data::ecs::AudioListener>();
    let _ = type_name::<khora_data::ecs::PlaybackState>();
    let _ = playback_state_fields as fn(&khora_data::ecs::PlaybackState);
    let _ = khora_data::ecs::PlaybackState::at;
    let _ = khora_data::ecs::PlaybackState::ended;
    let _ = khora_data::ecs::PlaybackState::check;
    is_clone::<khora_data::ecs::PlaybackState>();
    is_debug::<khora_data::ecs::PlaybackState>();
    is_partial_eq::<khora_data::ecs::PlaybackState>();
    let _ = type_name::<khora_data::ecs::AudioSource>();
    let _ = audio_source_fields as fn(&khora_data::ecs::AudioSource);
    let _ = khora_data::ecs::AudioSource::new;
    is_clone::<khora_data::ecs::AudioSource>();
    is_component::<khora_data::ecs::AudioSource>();
    is_debug::<khora_data::ecs::AudioSource>();
    is_default::<khora_data::ecs::AudioSource>();
    let _ = type_name::<khora_data::ecs::ProjectionType>();
    let _ = projection_type_variants as fn(&khora_data::ecs::ProjectionType);
    is_clone::<khora_data::ecs::ProjectionType>();
    is_copy::<khora_data::ecs::ProjectionType>();
    is_debug::<khora_data::ecs::ProjectionType>();
    is_partial_eq::<khora_data::ecs::ProjectionType>();
    let _ = type_name::<khora_data::ecs::Camera>();
    let _ = camera_fields as fn(&khora_data::ecs::Camera);
    let _ = khora_data::ecs::Camera::new_perspective;
    let _ = khora_data::ecs::Camera::new_orthographic;
    let _ = khora_data::ecs::Camera::default_perspective;
    let _ = khora_data::ecs::Camera::default_orthographic;
    let _ = khora_data::ecs::Camera::projection_matrix;
    is_clone::<khora_data::ecs::Camera>();
    is_component::<khora_data::ecs::Camera>();
    is_copy::<khora_data::ecs::Camera>();
    is_debug::<khora_data::ecs::Camera>();
    is_default::<khora_data::ecs::Camera>();
    is_partial_eq::<khora_data::ecs::Camera>();
    let _ = type_name::<khora_data::ecs::Children>();
    let _ = children_fields as fn(&khora_data::ecs::Children);
    is_clone::<khora_data::ecs::Children>();
    is_component::<khora_data::ecs::Children>();
    is_debug::<khora_data::ecs::Children>();
    is_default::<khora_data::ecs::Children>();
    is_eq::<khora_data::ecs::Children>();
    is_partial_eq::<khora_data::ecs::Children>();
    let _ = type_name::<khora_data::ecs::GlobalTransform>();
    let _ = global_transform_fields as fn(&khora_data::ecs::GlobalTransform);
    let _ = khora_data::ecs::GlobalTransform::new;
    let _ = khora_data::ecs::GlobalTransform::identity;
    let _ = khora_data::ecs::GlobalTransform::to_matrix;
    let _ = khora_data::ecs::GlobalTransform::at_position;
    is_clone::<khora_data::ecs::GlobalTransform>();
    is_component::<khora_data::ecs::GlobalTransform>();
    is_copy::<khora_data::ecs::GlobalTransform>();
    is_debug::<khora_data::ecs::GlobalTransform>();
    is_default::<khora_data::ecs::GlobalTransform>();
    is_partial_eq::<khora_data::ecs::GlobalTransform>();
    let _ = type_name::<khora_data::ecs::Light>();
    let _ = light_fields as fn(&khora_data::ecs::Light);
    let _ = khora_data::ecs::Light::new;
    let _ = khora_data::ecs::Light::directional;
    let _ = khora_data::ecs::Light::point;
    let _ = khora_data::ecs::Light::spot;
    is_clone::<khora_data::ecs::Light>();
    is_component::<khora_data::ecs::Light>();
    is_debug::<khora_data::ecs::Light>();
    is_default::<khora_data::ecs::Light>();
    let _ = type_name::<khora_data::ecs::AssetRef<Mesh>>();
    let _ = type_name::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    let _ = asset_ref_variants as fn(&khora_data::ecs::AssetRef<Mesh>);
    let _ = khora_data::ecs::AssetRef::<Mesh>::uuid;
    let _ = khora_data::ecs::AssetRef::<Mesh>::is_made;
    is_clone::<khora_data::ecs::AssetRef<Mesh>>();
    is_component::<khora_data::ecs::AssetRef<Mesh>>();
    is_debug::<khora_data::ecs::AssetRef<Mesh>>();
    is_partial_eq::<khora_data::ecs::AssetRef<Mesh>>();
    is_clone::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    is_component::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    is_debug::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    is_partial_eq::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    is_serialize::<khora_data::ecs::AssetRef<Mesh>>();
    is_deserialize_owned::<khora_data::ecs::AssetRef<Mesh>>();
    is_serialize::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    is_deserialize_owned::<khora_data::ecs::AssetRef<Box<dyn Material>>>();
    let _ = type_name::<khora_data::ecs::Name>();
    let _ = name_fields as fn(&khora_data::ecs::Name);
    let _ = methods_taking_impl_into as fn(&mut khora_data::ecs::Tag);
    let _ = khora_data::ecs::Name::as_str;
    is_clone::<khora_data::ecs::Name>();
    is_component::<khora_data::ecs::Name>();
    is_debug::<khora_data::ecs::Name>();
    is_default::<khora_data::ecs::Name>();
    is_display::<khora_data::ecs::Name>();
    is_eq::<khora_data::ecs::Name>();
    is_partial_eq::<khora_data::ecs::Name>();
    let _ = type_name::<khora_data::ecs::Parent>();
    let _ = parent_fields as fn(&khora_data::ecs::Parent);
    is_clone::<khora_data::ecs::Parent>();
    is_component::<khora_data::ecs::Parent>();
    is_copy::<khora_data::ecs::Parent>();
    is_debug::<khora_data::ecs::Parent>();
    is_default::<khora_data::ecs::Parent>();
    is_eq::<khora_data::ecs::Parent>();
    is_partial_eq::<khora_data::ecs::Parent>();
    let _ = type_name::<khora_data::ecs::ActiveEvents>();
    is_clone::<khora_data::ecs::ActiveEvents>();
    is_component::<khora_data::ecs::ActiveEvents>();
    is_copy::<khora_data::ecs::ActiveEvents>();
    is_debug::<khora_data::ecs::ActiveEvents>();
    is_default::<khora_data::ecs::ActiveEvents>();
    let _ = type_name::<khora_data::ecs::BodyMotion>();
    let _ = body_motion_fields as fn(&khora_data::ecs::BodyMotion);
    is_clone::<khora_data::ecs::BodyMotion>();
    is_component::<khora_data::ecs::BodyMotion>();
    is_copy::<khora_data::ecs::BodyMotion>();
    is_debug::<khora_data::ecs::BodyMotion>();
    is_default::<khora_data::ecs::BodyMotion>();
    is_partial_eq::<khora_data::ecs::BodyMotion>();
    let _ = type_name::<khora_data::ecs::Collider>();
    let _ = collider_fields as fn(&khora_data::ecs::Collider);
    let _ = khora_data::ecs::Collider::new_box;
    let _ = khora_data::ecs::Collider::new_sphere;
    is_clone::<khora_data::ecs::Collider>();
    is_component::<khora_data::ecs::Collider>();
    is_debug::<khora_data::ecs::Collider>();
    is_default::<khora_data::ecs::Collider>();
    let _ = type_name::<khora_data::ecs::KinematicCharacterController>();
    let _ =
        kinematic_character_controller_fields as fn(&khora_data::ecs::KinematicCharacterController);
    is_clone::<khora_data::ecs::KinematicCharacterController>();
    is_component::<khora_data::ecs::KinematicCharacterController>();
    is_debug::<khora_data::ecs::KinematicCharacterController>();
    is_default::<khora_data::ecs::KinematicCharacterController>();
    let _ = type_name::<khora_data::ecs::PhysicsDebugData>();
    let _ = physics_debug_data_fields as fn(&khora_data::ecs::PhysicsDebugData);
    is_clone::<khora_data::ecs::PhysicsDebugData>();
    is_component::<khora_data::ecs::PhysicsDebugData>();
    is_debug::<khora_data::ecs::PhysicsDebugData>();
    is_default::<khora_data::ecs::PhysicsDebugData>();
    let _ = type_name::<khora_data::ecs::BodyOrigin>();
    let _ = [
        khora_data::ecs::BodyOrigin::Read,
        khora_data::ecs::BodyOrigin::Made,
    ];
    is_clone::<khora_data::ecs::BodyOrigin>();
    is_copy::<khora_data::ecs::BodyOrigin>();
    is_debug::<khora_data::ecs::BodyOrigin>();
    is_default::<khora_data::ecs::BodyOrigin>();
    let _ = type_name::<khora_data::ecs::RigidBody>();
    let _ = rigid_body_fields as fn(&khora_data::ecs::RigidBody);
    let _ = khora_data::ecs::RigidBody::new_dynamic;
    let _ = khora_data::ecs::RigidBody::new_static;
    is_clone::<khora_data::ecs::RigidBody>();
    is_component::<khora_data::ecs::RigidBody>();
    is_debug::<khora_data::ecs::RigidBody>();
    is_default::<khora_data::ecs::RigidBody>();
    let _ = type_name::<khora_data::ecs::Simulated>();
    is_clone::<khora_data::ecs::Simulated>();
    is_component::<khora_data::ecs::Simulated>();
    is_copy::<khora_data::ecs::Simulated>();
    is_debug::<khora_data::ecs::Simulated>();
    is_default::<khora_data::ecs::Simulated>();
    let _ = type_name::<khora_data::ecs::SimulatedTransform>();
    let _ = simulated_transform_fields as fn(&khora_data::ecs::SimulatedTransform);
    let _ = khora_data::ecs::SimulatedTransform::from_parts;
    let _ = khora_data::ecs::SimulatedTransform::translation;
    let _ = khora_data::ecs::SimulatedTransform::rotation;
    is_clone::<khora_data::ecs::SimulatedTransform>();
    is_component::<khora_data::ecs::SimulatedTransform>();
    is_copy::<khora_data::ecs::SimulatedTransform>();
    is_debug::<khora_data::ecs::SimulatedTransform>();
    is_default::<khora_data::ecs::SimulatedTransform>();
    is_partial_eq::<khora_data::ecs::SimulatedTransform>();
    let _ = type_name::<khora_data::ecs::Tag>();
    let _ = tag_fields as fn(&khora_data::ecs::Tag);
    let _ = khora_data::ecs::Tag::new;
    let _ = khora_data::ecs::Tag::remove;
    let _ = khora_data::ecs::Tag::contains;
    let _ = khora_data::ecs::Tag::len;
    let _ = khora_data::ecs::Tag::is_empty;
    let _ = khora_data::ecs::Tag::iter;
    is_clone::<khora_data::ecs::Tag>();
    is_component::<khora_data::ecs::Tag>();
    is_debug::<khora_data::ecs::Tag>();
    is_default::<khora_data::ecs::Tag>();
    is_eq::<khora_data::ecs::Tag>();
    is_partial_eq::<khora_data::ecs::Tag>();
    let _ = type_name::<khora_data::ecs::Teleported>();
    is_clone::<khora_data::ecs::Teleported>();
    is_component::<khora_data::ecs::Teleported>();
    is_copy::<khora_data::ecs::Teleported>();
    is_debug::<khora_data::ecs::Teleported>();
    is_default::<khora_data::ecs::Teleported>();
    let _ = type_name::<khora_data::ecs::Dormant>();
    let _ = |dormant: khora_data::ecs::Dormant| {
        let _: Vec<khora_core::asset::AssetUUID> = dormant.needs;
        let _: Vec<khora_core::ecs::entity::EntityId> = dormant.names;
    };
    is_clone::<khora_data::ecs::Dormant>();
    is_component::<khora_data::ecs::Dormant>();
    is_debug::<khora_data::ecs::Dormant>();
    is_default::<khora_data::ecs::Dormant>();
    is_eq::<khora_data::ecs::Dormant>();
    let _ = type_name::<khora_data::ecs::Traveller>();
    let _ = |traveller: khora_data::ecs::Traveller| -> String { traveller.name };
    let _ = khora_data::ecs::Traveller::id;
    is_clone::<khora_data::ecs::Traveller>();
    is_component::<khora_data::ecs::Traveller>();
    is_debug::<khora_data::ecs::Traveller>();
    is_default::<khora_data::ecs::Traveller>();
    is_eq::<khora_data::ecs::Traveller>();
    let _ = type_name::<khora_data::ecs::Transform>();
    let _ = transform_fields as fn(&khora_data::ecs::Transform);
    let _ = khora_data::ecs::Transform::new;
    let _ = khora_data::ecs::Transform::from_translation;
    let _ = khora_data::ecs::Transform::identity;
    let _ = khora_data::ecs::Transform::to_mat4;
    is_clone::<khora_data::ecs::Transform>();
    is_component::<khora_data::ecs::Transform>();
    is_copy::<khora_data::ecs::Transform>();
    is_debug::<khora_data::ecs::Transform>();
    is_default::<khora_data::ecs::Transform>();
    is_partial_eq::<khora_data::ecs::Transform>();
    let _ = type_name::<khora_data::ecs::EntityProblem>();
    let _ = entity_problem_fields as fn(&khora_data::ecs::EntityProblem);
    is_clone::<khora_data::ecs::EntityProblem>();
    is_debug::<khora_data::ecs::EntityProblem>();
    is_partial_eq::<khora_data::ecs::EntityProblem>();
    let _ = type_name::<khora_data::ecs::EntityCheckRegistration>();
    let _ = entity_check_registration_fields as fn(&khora_data::ecs::EntityCheckRegistration);
    let _ = type_name::<khora_data::ecs::EntityMetadata>();
    is_clone::<khora_data::ecs::EntityMetadata>();
    is_debug::<khora_data::ecs::EntityMetadata>();
    is_default::<khora_data::ecs::EntityMetadata>();
    let _ = type_name::<dyn khora_data::ecs::AnyVec>();
    any_vec_trait_items::<dyn khora_data::ecs::AnyVec>();
    let _ = type_name::<khora_data::ecs::PageIndex>();
    let _ = page_index_fields as fn(&khora_data::ecs::PageIndex);
    is_clone::<khora_data::ecs::PageIndex>();
    is_copy::<khora_data::ecs::PageIndex>();
    is_debug::<khora_data::ecs::PageIndex>();
    is_eq::<khora_data::ecs::PageIndex>();
    is_hash::<khora_data::ecs::PageIndex>();
    is_partial_eq::<khora_data::ecs::PageIndex>();
    let _ = type_name::<khora_data::ecs::ComponentPage>();
    world_query_trait_items::<&'static khora_data::ecs::Transform>();
    world_query_trait_items::<&'static mut khora_data::ecs::Transform>();
    world_query_trait_items::<khora_data::ecs::Without<khora_data::ecs::Transform>>();
    let _ = type_name::<khora_data::ecs::Query<'static, &'static khora_data::ecs::Transform>>();
    let _ = type_name::<khora_data::ecs::Without<khora_data::ecs::Transform>>();
    let _ = type_name::<khora_data::ecs::QueryMut<'static, &'static khora_data::ecs::Transform>>();
    let _ = type_name::<khora_data::ecs::SemanticDomain>();
    let _ = semantic_domain_variants as fn(&khora_data::ecs::SemanticDomain);
    let _ = khora_data::ecs::SemanticDomain::COUNT;
    let _ = khora_data::ecs::SemanticDomain::index;
    is_clone::<khora_data::ecs::SemanticDomain>();
    is_copy::<khora_data::ecs::SemanticDomain>();
    is_debug::<khora_data::ecs::SemanticDomain>();
    is_eq::<khora_data::ecs::SemanticDomain>();
    is_hash::<khora_data::ecs::SemanticDomain>();
    is_partial_eq::<khora_data::ecs::SemanticDomain>();
    let _ = type_name::<khora_data::ecs::ComponentProvenance>();
    let _ = component_provenance_variants as fn(&khora_data::ecs::ComponentProvenance);
    let _ = khora_data::ecs::ComponentProvenance::is_hand_authorable;
    let _ = khora_data::ecs::ComponentProvenance::is_copied_on_duplicate;
    is_clone::<khora_data::ecs::ComponentProvenance>();
    is_copy::<khora_data::ecs::ComponentProvenance>();
    is_debug::<khora_data::ecs::ComponentProvenance>();
    is_default::<khora_data::ecs::ComponentProvenance>();
    is_eq::<khora_data::ecs::ComponentProvenance>();
    is_hash::<khora_data::ecs::ComponentProvenance>();
    is_partial_eq::<khora_data::ecs::ComponentProvenance>();
    let _ = type_name::<khora_data::ecs::LayoutPolicy>();
    let _ = layout_policy_variants as fn(&khora_data::ecs::LayoutPolicy);
    is_clone::<khora_data::ecs::LayoutPolicy>();
    is_copy::<khora_data::ecs::LayoutPolicy>();
    is_debug::<khora_data::ecs::LayoutPolicy>();
    is_default::<khora_data::ecs::LayoutPolicy>();
    is_eq::<khora_data::ecs::LayoutPolicy>();
    is_partial_eq::<khora_data::ecs::LayoutPolicy>();
    let _ = type_name::<khora_data::ecs::AccessCounters>();
    let _ = access_counters_fields as fn(&khora_data::ecs::AccessCounters);
    is_debug::<khora_data::ecs::AccessCounters>();
    is_default::<khora_data::ecs::AccessCounters>();
    let _ = type_name::<khora_data::ecs::ComponentRegistry>();
    let _ = khora_data::ecs::ComponentRegistry::get_domain;
    let _ = khora_data::ecs::ComponentRegistry::layout_of;
    let _ = khora_data::ecs::ComponentRegistry::set_layout;
    let _ = khora_data::ecs::ComponentRegistry::record_access;
    let _ = khora_data::ecs::ComponentRegistry::access_stats;
    let _ = khora_data::ecs::ComponentRegistry::size_of;
    let _ = khora_data::ecs::ComponentRegistry::access_snapshot;
    is_debug::<khora_data::ecs::ComponentRegistry>();
    is_default::<khora_data::ecs::ComponentRegistry>();
    let _ = type_name::<khora_data::ecs::ComponentDomainRegistration>();
    let _ =
        component_domain_registration_fields as fn(&khora_data::ecs::ComponentDomainRegistration);
    let _ = type_name::<khora_data::ecs::ComponentKey>();
    let _ = component_key_variants as fn(&khora_data::ecs::ComponentKey);
    let _ = khora_data::ecs::ComponentKey::of::<khora_data::ecs::Transform>;
    is_clone::<khora_data::ecs::ComponentKey>();
    is_copy::<khora_data::ecs::ComponentKey>();
    is_debug::<khora_data::ecs::ComponentKey>();
    is_eq::<khora_data::ecs::ComponentKey>();
    is_hash::<khora_data::ecs::ComponentKey>();
    is_partial_eq::<khora_data::ecs::ComponentKey>();
    let _ = type_name::<khora_data::ecs::RustIdentity>();
    let _ = rust_identity_fields as fn(&khora_data::ecs::RustIdentity);
    let _ = type_name::<khora_data::ecs::ComponentVTable>();
    let _ = component_vtable_fields as fn(&khora_data::ecs::ComponentVTable);
    let _ = khora_data::ecs::ComponentRegistry::vtable;
    let _ = khora_data::ecs::ComponentRegistry::key_named;
    let _ = khora_data::ecs::ComponentRegistry::domain_of;
    let _ = khora_data::ecs::ComponentRegistry::len;
    let _ = khora_data::ecs::ComponentRegistry::is_empty;
    let _ = khora_data::ecs::ComponentRegistry::iter;
    let _ = type_name::<dyn khora_data::ecs::ColumnOps>();
    column_ops_trait_items::<dyn khora_data::ecs::ColumnOps>();
    let _ = type_name::<khora_data::ecs::FieldKind>();
    let _ = field_kind_variants as fn(&khora_data::ecs::FieldKind);
    is_clone::<khora_data::ecs::FieldKind>();
    is_copy::<khora_data::ecs::FieldKind>();
    is_debug::<khora_data::ecs::FieldKind>();
    is_eq::<khora_data::ecs::FieldKind>();
    is_partial_eq::<khora_data::ecs::FieldKind>();
    let _ = type_name::<khora_data::ecs::PackedField>();
    let _ = packed_field_fields as fn(&khora_data::ecs::PackedField);
    is_clone::<khora_data::ecs::PackedField>();
    is_debug::<khora_data::ecs::PackedField>();
    let _ = type_name::<khora_data::ecs::PackedLayout>();
    let _ = khora_data::ecs::PackedLayout::new;
    let _ = khora_data::ecs::PackedLayout::fields;
    let _ = khora_data::ecs::PackedLayout::slot_of;
    is_clone::<khora_data::ecs::PackedLayout>();
    is_debug::<khora_data::ecs::PackedLayout>();
    let _ = type_name::<khora_data::ecs::LayoutError>();
    is_debug::<khora_data::ecs::LayoutError>();
    let _ = type_name::<khora_data::ecs::FieldError>();
    let _ = field_error_fields as fn(&khora_data::ecs::FieldError);
    is_debug::<khora_data::ecs::FieldError>();
    is_partial_eq::<khora_data::ecs::FieldError>();
    let _ = type_name::<khora_data::ecs::RuntimeComponentDecl>();
    let _ = runtime_component_decl_fields as fn(&khora_data::ecs::RuntimeComponentDecl);
    let _ = type_name::<khora_data::ecs::ColumnWriteReport>();
    let _ = column_write_report_fields as fn(&khora_data::ecs::ColumnWriteReport);
    is_clone::<khora_data::ecs::ColumnWriteReport>();
    is_debug::<khora_data::ecs::ColumnWriteReport>();
    is_eq::<khora_data::ecs::ColumnWriteReport>();
    is_partial_eq::<khora_data::ecs::ColumnWriteReport>();
    #[allow(clippy::type_complexity)]
    let _: fn(
        &mut khora_data::ecs::World,
        khora_data::ecs::ComponentKey,
        &[usize],
        Vec<(
            khora_core::ecs::entity::EntityId,
            &'static [khora_core::script::ScriptValue],
        )>,
    ) -> khora_data::ecs::ColumnWriteReport = khora_data::ecs::World::write_column;
    let _ = type_name::<khora_data::ecs::RelayoutReport>();
    let _ = relayout_report_fields as fn(&khora_data::ecs::RelayoutReport);
    is_debug::<khora_data::ecs::RelayoutReport>();
    is_partial_eq::<khora_data::ecs::RelayoutReport>();
    is_clone::<khora_data::ecs::RelayoutReport>();
    let _: fn(&khora_data::ecs::RelayoutReport) -> bool =
        khora_data::ecs::RelayoutReport::lost_nothing;
    let _ = khora_data::ecs::RelayoutReport::lost_in;
    let _ = type_name::<khora_data::ecs::SheetId>();
    is_copy::<khora_data::ecs::SheetId>();
    is_debug::<khora_data::ecs::SheetId>();
    is_eq::<khora_data::ecs::SheetId>();
    is_hash::<khora_data::ecs::SheetId>();
    let _ = type_name::<khora_data::ecs::WipedSheet>();
    let _ = wiped_sheet_fields as fn(&khora_data::ecs::WipedSheet);
    is_debug::<khora_data::ecs::WipedSheet>();
    let _ = type_name::<khora_data::ecs::LostValue>();
    let _ = lost_value_fields as fn(&khora_data::ecs::LostValue);
    is_debug::<khora_data::ecs::LostValue>();
    is_clone::<khora_data::ecs::LostValue>();
    is_partial_eq::<khora_data::ecs::LostValue>();
    let _ = type_name::<khora_data::ecs::LossCause>();
    is_debug::<khora_data::ecs::LossCause>();
    is_eq::<khora_data::ecs::LossCause>();
    let _: fn(khora_data::ecs::LossCause) -> &'static str = khora_data::ecs::LossCause::reason;
    let _ = [
        khora_data::ecs::LossCause::FieldDropped,
        khora_data::ecs::LossCause::Retyped,
        khora_data::ecs::LossCause::Inexact,
        khora_data::ecs::LossCause::Refused,
    ];
    let _ = type_name::<khora_data::ecs::RegisterError>();
    let _ = register_error_variants as fn(&khora_data::ecs::RegisterError);
    is_debug::<khora_data::ecs::RegisterError>();
    is_partial_eq::<khora_data::ecs::RegisterError>();
    let _ = type_name::<khora_data::ecs::RowError>();
    let _ = row_error_variants as fn(&khora_data::ecs::RowError);
    is_debug::<khora_data::ecs::RowError>();
    is_partial_eq::<khora_data::ecs::RowError>();
    let _ = type_name::<khora_data::ecs::RowRef<'static>>();
    let _ = khora_data::ecs::RowRef::key;
    let _ = khora_data::ecs::RowRef::vtable;
    let _ = khora_data::ecs::RowRef::field;
    let _ = type_name::<khora_data::ecs::BehaviorComponent<'static>>();
    let _ = behavior_component_fields as fn(&khora_data::ecs::BehaviorComponent<'static>);
    is_clone::<khora_data::ecs::BehaviorComponent<'static>>();
    is_debug::<khora_data::ecs::BehaviorComponent<'static>>();
    is_partial_eq::<khora_data::ecs::BehaviorComponent<'static>>();
    let _: fn(&khora_data::ecs::World) -> Vec<khora_data::ecs::BehaviorComponent<'_>> =
        khora_data::ecs::World::behavior_components;
    let _ = type_name::<khora_data::ecs::RowMut<'static>>();
    let _ = khora_data::ecs::RowMut::key;
    let _ = khora_data::ecs::RowMut::vtable;
    let _ = khora_data::ecs::RowMut::field;
    let _ = khora_data::ecs::RowMut::set_field;
    let _ = type_name::<khora_data::ecs::AddComponentError>();
    let _ = add_component_error_variants as fn(&khora_data::ecs::AddComponentError);
    is_debug::<khora_data::ecs::AddComponentError>();
    is_eq::<khora_data::ecs::AddComponentError>();
    is_partial_eq::<khora_data::ecs::AddComponentError>();
    let _ = type_name::<khora_data::ecs::RemoveComponentError>();
    let _ = remove_component_error_variants as fn(&khora_data::ecs::RemoveComponentError);
    is_debug::<khora_data::ecs::RemoveComponentError>();
    is_eq::<khora_data::ecs::RemoveComponentError>();
    is_partial_eq::<khora_data::ecs::RemoveComponentError>();
    let _ = type_name::<khora_data::ecs::SpawnError>();
    let _ = spawn_error_variants as fn(&khora_data::ecs::SpawnError);
    is_debug::<khora_data::ecs::SpawnError>();
    is_eq::<khora_data::ecs::SpawnError>();
    is_partial_eq::<khora_data::ecs::SpawnError>();
    let _ = type_name::<khora_data::ecs::World>();
    let _ = khora_data::ecs::World::new;
    let _ = khora_data::ecs::World::with_identity_seed;
    let _ = khora_data::ecs::World::component_domain;
    let _ = khora_data::ecs::World::component_layout;
    let _ = khora_data::ecs::World::component_access_stats;
    let _ = khora_data::ecs::World::entity_count;
    let _ = khora_data::ecs::World::component_access_snapshot;
    let _ = khora_data::ecs::World::domain_epoch;
    let _ = khora_data::ecs::World::instance_id;
    let _: fn(&mut khora_data::ecs::World) -> khora_data::ecs::SheetId =
        khora_data::ecs::World::lay_sheet;
    let _: fn(&mut khora_data::ecs::World) -> Option<khora_data::ecs::WipedSheet> =
        khora_data::ecs::World::wipe_sheet;
    let _: fn(&mut khora_data::ecs::World) -> Option<khora_data::ecs::SheetId> =
        khora_data::ecs::World::press_sheet;
    let _ = khora_data::ecs::World::laid_sheets;
    let _: fn(&khora_data::ecs::World) -> khora_data::ecs::Tick =
        khora_data::ecs::World::returned_at;
    let _: fn(&khora_data::ecs::World) -> Option<khora_core::ecs::ZoneId> =
        khora_data::ecs::World::active_zone;
    let _: fn(&mut khora_data::ecs::World, Option<khora_core::ecs::ZoneId>) =
        khora_data::ecs::World::set_active_zone;
    let _ = khora_data::ecs::World::zone_of;
    let _ = khora_data::ecs::World::move_to_zone;
    let _ = khora_data::ecs::World::zones;
    let _: fn(
        &mut khora_data::ecs::World,
        khora_core::ecs::ZoneId,
    ) -> khora_data::ecs::DetachedZone = khora_data::ecs::World::take_zone_out;
    let _: fn(
        &mut khora_data::ecs::World,
        khora_data::ecs::DetachedZone,
    ) -> Result<(), khora_data::ecs::DetachedZone> = khora_data::ecs::World::put_zone_in;
    let _: fn(&mut khora_data::ecs::World, khora_data::ecs::DetachedZone) =
        khora_data::ecs::World::forget_zone;
    let _ = type_name::<khora_data::ecs::DetachedZone>();
    is_send::<khora_data::ecs::DetachedZone>();
    let _ = khora_data::ecs::DetachedZone::zone;
    let _ = khora_data::ecs::DetachedZone::len;
    let _ = khora_data::ecs::DetachedZone::is_empty;
    let _ = khora_data::ecs::DetachedZone::entities;
    let _: fn(&khora_data::ecs::DetachedZone) -> khora_data::ecs::WorldPhoto =
        khora_data::ecs::DetachedZone::to_world;
    let _: fn(
        &khora_data::ecs::World,
    ) -> Vec<(
        khora_core::ecs::entity::EntityId,
        khora_core::ecs::PersistentId,
    )> = khora_data::ecs::World::travellers;
    let _: fn(
        &mut khora_data::ecs::World,
        khora_core::ecs::ZoneId,
    ) -> Vec<khora_core::ecs::entity::EntityId> = khora_data::ecs::World::let_travellers_off;
    let _ = khora_data::ecs::World::spawn::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::try_spawn::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::contains;
    let _ = khora_data::ecs::World::set_parent;
    let _ = khora_data::ecs::World::despawn_subtree;
    let _ = khora_data::ecs::World::is_descendant_of;
    let _ = khora_data::ecs::World::persistent_id;
    let _ = khora_data::ecs::World::entity_with_id;
    let _ = khora_data::ecs::World::mark_authored;
    let _ = khora_data::ecs::World::set_persistent_id;
    let _ = khora_data::ecs::World::reserve_entity;
    let _ = khora_data::ecs::World::spawn_reserved;
    let _ = khora_data::ecs::World::release_reserved;
    let _ = khora_data::ecs::World::despawn;
    let _ = khora_data::ecs::World::query::<&'static khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::query_mut::<&'static khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::register_component::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::add_component::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::remove_component::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::remove_component_domain::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::get_mut::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::get_many_mut::<khora_data::ecs::Transform, 2>;
    let _ = khora_data::ecs::World::get::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::clone_component::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::set_component::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::iter_entities;
    let _ = khora_data::ecs::World::components;
    let _ = khora_data::ecs::World::try_register_component::<khora_data::ecs::Transform>;
    let _ = khora_data::ecs::World::register_runtime_component;
    let _ = khora_data::ecs::World::relayout;
    let _ = khora_data::ecs::World::add_runtime_component;
    let _ = khora_data::ecs::World::remove_component_by_key;
    let _ = khora_data::ecs::World::row;
    let _ = khora_data::ecs::World::holders_changed_since;
    let _ = khora_data::ecs::World::row_mut;
    is_ui_layout_view::<khora_data::ecs::World>();
    is_default::<khora_data::ecs::World>();
}

#[test]
fn module_flow_paths_still_resolve() {
    let _ = type_name::<khora_data::flow::audio::AudioSourceSnapshot>();
    let _ = type_name::<khora_data::flow::AudioSourceSnapshot>();
    same_type(
        PhantomData::<khora_data::flow::AudioSourceSnapshot>,
        PhantomData::<khora_data::flow::audio::AudioSourceSnapshot>,
    );
    let _ = audio_source_snapshot_fields as fn(&khora_data::flow::audio::AudioSourceSnapshot);
    is_clone::<khora_data::flow::audio::AudioSourceSnapshot>();
    is_debug::<khora_data::flow::audio::AudioSourceSnapshot>();
    let _ = type_name::<khora_data::flow::audio::AudioPlaybackUpdate>();
    let _ = type_name::<khora_data::flow::AudioPlaybackUpdate>();
    same_type(
        PhantomData::<khora_data::flow::AudioPlaybackUpdate>,
        PhantomData::<khora_data::flow::audio::AudioPlaybackUpdate>,
    );
    let _ = audio_playback_update_fields as fn(&khora_data::flow::audio::AudioPlaybackUpdate);
    is_clone::<khora_data::flow::audio::AudioPlaybackUpdate>();
    is_debug::<khora_data::flow::audio::AudioPlaybackUpdate>();
    let _ = type_name::<khora_data::flow::audio::AudioPlaybackWriteback>();
    let _ = type_name::<khora_data::flow::AudioPlaybackWriteback>();
    same_type(
        PhantomData::<khora_data::flow::AudioPlaybackWriteback>,
        PhantomData::<khora_data::flow::audio::AudioPlaybackWriteback>,
    );
    let _ = audio_playback_writeback_fields as fn(&khora_data::flow::audio::AudioPlaybackWriteback);
    is_clone::<khora_data::flow::audio::AudioPlaybackWriteback>();
    is_debug::<khora_data::flow::audio::AudioPlaybackWriteback>();
    is_default::<khora_data::flow::audio::AudioPlaybackWriteback>();
    let _ = type_name::<khora_data::flow::audio::AudioView>();
    let _ = type_name::<khora_data::flow::AudioView>();
    same_type(
        PhantomData::<khora_data::flow::AudioView>,
        PhantomData::<khora_data::flow::audio::AudioView>,
    );
    let _ = audio_view_fields as fn(&khora_data::flow::audio::AudioView);
    is_clone::<khora_data::flow::audio::AudioView>();
    is_debug::<khora_data::flow::audio::AudioView>();
    is_default::<khora_data::flow::audio::AudioView>();
    let _ = type_name::<khora_data::flow::audio::AudioFlow>();
    let _ = type_name::<khora_data::flow::AudioFlow>();
    same_type(
        PhantomData::<khora_data::flow::AudioFlow>,
        PhantomData::<khora_data::flow::audio::AudioFlow>,
    );
    is_default::<khora_data::flow::audio::AudioFlow>();
    let _ = type_name::<khora_data::flow::physics::PhysicsView>();
    let _ = type_name::<khora_data::flow::PhysicsView>();
    same_type(
        PhantomData::<khora_data::flow::PhysicsView>,
        PhantomData::<khora_data::flow::physics::PhysicsView>,
    );
    let _ = physics_view_fields as fn(&khora_data::flow::physics::PhysicsView);
    is_clone::<khora_data::flow::physics::PhysicsView>();
    is_debug::<khora_data::flow::physics::PhysicsView>();
    is_default::<khora_data::flow::physics::PhysicsView>();
    let _ = type_name::<khora_data::flow::physics::PhysicsStepResult>();
    let _ = type_name::<khora_data::flow::PhysicsStepResult>();
    same_type(
        PhantomData::<khora_data::flow::PhysicsStepResult>,
        PhantomData::<khora_data::flow::physics::PhysicsStepResult>,
    );
    let _ = physics_step_result_fields as fn(&khora_data::flow::physics::PhysicsStepResult);
    is_clone::<khora_data::flow::physics::PhysicsStepResult>();
    is_copy::<khora_data::flow::physics::PhysicsStepResult>();
    is_debug::<khora_data::flow::physics::PhysicsStepResult>();
    is_default::<khora_data::flow::physics::PhysicsStepResult>();
    let _ = type_name::<khora_data::flow::physics::PhysicsFlow>();
    let _ = type_name::<khora_data::flow::PhysicsFlow>();
    same_type(
        PhantomData::<khora_data::flow::PhysicsFlow>,
        PhantomData::<khora_data::flow::physics::PhysicsFlow>,
    );
    is_default::<khora_data::flow::physics::PhysicsFlow>();
    let _ = type_name::<khora_data::flow::render::RenderFlow>();
    let _ = type_name::<khora_data::flow::RenderFlow>();
    same_type(
        PhantomData::<khora_data::flow::RenderFlow>,
        PhantomData::<khora_data::flow::render::RenderFlow>,
    );
    is_default::<khora_data::flow::render::RenderFlow>();
    let _ = type_name::<khora_data::flow::script::ScriptProgram>();
    let _ = type_name::<khora_data::flow::ScriptProgram>();
    same_type(
        PhantomData::<khora_data::flow::ScriptProgram>,
        PhantomData::<khora_data::flow::script::ScriptProgram>,
    );
    let _ = script_program_fields as fn(&khora_data::flow::script::ScriptProgram);
    is_clone::<khora_data::flow::script::ScriptProgram>();
    is_debug::<khora_data::flow::script::ScriptProgram>();
    is_eq::<khora_data::flow::script::ScriptProgram>();
    is_hash::<khora_data::flow::script::ScriptProgram>();
    is_partial_eq::<khora_data::flow::script::ScriptProgram>();
    let _ = type_name::<khora_data::flow::script::ScriptInstance>();
    let _ = type_name::<khora_data::flow::ScriptInstance>();
    same_type(
        PhantomData::<khora_data::flow::ScriptInstance>,
        PhantomData::<khora_data::flow::script::ScriptInstance>,
    );
    let _ = script_instance_fields as fn(&khora_data::flow::script::ScriptInstance);
    is_clone::<khora_data::flow::script::ScriptInstance>();
    is_debug::<khora_data::flow::script::ScriptInstance>();
    is_partial_eq::<khora_data::flow::script::ScriptInstance>();
    let _ = type_name::<khora_data::flow::script::ScriptView>();
    let _ = type_name::<khora_data::flow::ScriptView>();
    same_type(
        PhantomData::<khora_data::flow::ScriptView>,
        PhantomData::<khora_data::flow::script::ScriptView>,
    );
    let _ = script_view_fields as fn(&khora_data::flow::script::ScriptView);
    let _ = khora_data::flow::script::ScriptView::program_of;
    let _ = khora_data::flow::script::ScriptView::len;
    let _ = khora_data::flow::script::ScriptView::is_empty;
    is_clone::<khora_data::flow::script::ScriptView>();
    is_debug::<khora_data::flow::script::ScriptView>();
    is_default::<khora_data::flow::script::ScriptView>();
    is_partial_eq::<khora_data::flow::script::ScriptView>();
    let _ = type_name::<khora_data::flow::script::ScriptFlow>();
    let _ = type_name::<khora_data::flow::ScriptFlow>();
    same_type(
        PhantomData::<khora_data::flow::ScriptFlow>,
        PhantomData::<khora_data::flow::script::ScriptFlow>,
    );
    is_default::<khora_data::flow::script::ScriptFlow>();
    let _ = type_name::<khora_data::flow::shadow::ShadowMatrices>();
    let _ = type_name::<khora_data::flow::ShadowMatrices>();
    same_type(
        PhantomData::<khora_data::flow::ShadowMatrices>,
        PhantomData::<khora_data::flow::shadow::ShadowMatrices>,
    );
    let _ = shadow_matrices_variants as fn(&khora_data::flow::shadow::ShadowMatrices);
    is_clone::<khora_data::flow::shadow::ShadowMatrices>();
    is_debug::<khora_data::flow::shadow::ShadowMatrices>();
    let _ = type_name::<khora_data::flow::shadow::ShadowView>();
    let _ = type_name::<khora_data::flow::ShadowView>();
    same_type(
        PhantomData::<khora_data::flow::ShadowView>,
        PhantomData::<khora_data::flow::shadow::ShadowView>,
    );
    let _ = shadow_view_fields as fn(&khora_data::flow::shadow::ShadowView);
    is_clone::<khora_data::flow::shadow::ShadowView>();
    is_debug::<khora_data::flow::shadow::ShadowView>();
    is_default::<khora_data::flow::shadow::ShadowView>();
    let _ = type_name::<khora_data::flow::shadow::ShadowFlow>();
    let _ = type_name::<khora_data::flow::ShadowFlow>();
    same_type(
        PhantomData::<khora_data::flow::ShadowFlow>,
        PhantomData::<khora_data::flow::shadow::ShadowFlow>,
    );
    is_default::<khora_data::flow::shadow::ShadowFlow>();
    let _ = type_name::<khora_data::flow::ui::UiFlow>();
    let _ = type_name::<khora_data::flow::UiFlow>();
    same_type(
        PhantomData::<khora_data::flow::UiFlow>,
        PhantomData::<khora_data::flow::ui::UiFlow>,
    );
    is_default::<khora_data::flow::ui::UiFlow>();
    let _ = type_name::<khora_data::flow::Selection>();
    let _ = selection_fields as fn(&khora_data::flow::Selection);
    let _ = khora_data::flow::Selection::new;
    let _ = khora_data::flow::Selection::from_entities;
    let _ = khora_data::flow::Selection::len;
    let _ = khora_data::flow::Selection::is_empty;
    is_clone::<khora_data::flow::Selection>();
    is_debug::<khora_data::flow::Selection>();
    is_default::<khora_data::flow::Selection>();
    flow_trait_items::<khora_data::flow::AudioFlow>();
    flow_trait_items::<khora_data::flow::PhysicsFlow>();
    flow_trait_items::<khora_data::flow::RenderFlow>();
    flow_trait_items::<khora_data::flow::ScriptFlow>();
    flow_trait_items::<khora_data::flow::ShadowFlow>();
    flow_trait_items::<khora_data::flow::UiFlow>();
    let _ = khora_data::flow::combine_cache_key::<[u64; 2]>;
    let _ = type_name::<khora_data::flow::FlowRegistration>();
    let _ = flow_registration_fields as fn(&khora_data::flow::FlowRegistration);
    let _ = khora_data::flow::run_flow_cached::<khora_data::flow::ScriptFlow>;
}

#[test]
fn module_gpu_paths_still_resolve() {
    let _ = type_name::<khora_data::gpu::SharedSamplers>();
    let _ = |samplers: khora_data::gpu::SharedSamplers| samplers.linear_repeat;
    is_copy::<khora_data::gpu::SharedSamplers>();
    is_debug::<khora_data::gpu::SharedSamplers>();
    is_eq::<khora_data::gpu::SharedSamplers>();
    let _ = type_name::<khora_data::assets::eviction::AssetEviction>();
    let _ = type_name::<khora_data::assets::AssetEviction>();
    let _ = type_name::<khora_data::AssetEviction>();
    same_type(
        PhantomData::<khora_data::assets::AssetEviction>,
        PhantomData::<khora_data::assets::eviction::AssetEviction>,
    );
    same_type(
        PhantomData::<khora_data::AssetEviction>,
        PhantomData::<khora_data::assets::eviction::AssetEviction>,
    );
    let _ = khora_data::assets::eviction::AssetEviction::new;
    let _ = khora_data::assets::eviction::AssetEviction::tick;
    let _ = khora_data::assets::eviction::AssetEviction::last_evicted_count;
    is_default::<khora_data::assets::eviction::AssetEviction>();
    let _ = type_name::<khora_data::assets::eviction::LivenessConfig>();
    same_type(
        PhantomData::<khora_data::assets::LivenessConfig>,
        PhantomData::<khora_data::assets::eviction::LivenessConfig>,
    );
    let _ = |config: khora_data::assets::LivenessConfig| {
        (
            config.min_dormant_runs,
            config.max_dormant_seconds,
            config.frees_per_run,
        )
    };
    is_copy::<khora_data::assets::LivenessConfig>();
    is_debug::<khora_data::assets::LivenessConfig>();
    is_partial_eq::<khora_data::assets::LivenessConfig>();
    is_default::<khora_data::assets::LivenessConfig>();
    let _ = |dormant: khora_data::assets::eviction::AsleepSince| {
        (dormant.since_run, dormant.since_seconds)
    };
    is_copy::<khora_data::assets::eviction::AsleepSince>();
    is_debug::<khora_data::assets::eviction::AsleepSince>();
    is_partial_eq::<khora_data::assets::eviction::AsleepSince>();
    let _ = khora_data::assets::eviction::Dormancy::observe;
    let _ = khora_data::assets::eviction::Dormancy::choose;
    let _ = khora_data::assets::eviction::Dormancy::dormant;
    let _ = khora_data::assets::eviction::Dormancy::observe_gone;
    let _ = khora_data::assets::eviction::AssetEviction::dormancy;
    is_debug::<khora_data::assets::eviction::Dormancy>();
    is_default::<khora_data::assets::eviction::Dormancy>();
    let _ = [
        khora_data::assets::eviction::Holder::Copies("gpu_mesh_sync"),
        khora_data::assets::eviction::Holder::Store(khora_core::asset::kinds::MESH),
    ];
    is_copy::<khora_data::assets::eviction::Holder>();
    is_debug::<khora_data::assets::eviction::Holder>();
    is_eq::<khora_data::assets::eviction::Holder>();
    let _ = type_name::<khora_data::gpu::ibl::EnvironmentMap>();
    let _ = type_name::<khora_data::gpu::EnvironmentMap>();
    let _ = type_name::<khora_data::EnvironmentMap>();
    same_type(
        PhantomData::<khora_data::gpu::EnvironmentMap>,
        PhantomData::<khora_data::gpu::ibl::EnvironmentMap>,
    );
    same_type(
        PhantomData::<khora_data::EnvironmentMap>,
        PhantomData::<khora_data::gpu::ibl::EnvironmentMap>,
    );
    let _ = environment_map_fields as fn(&khora_data::gpu::ibl::EnvironmentMap);
    let _ = khora_data::gpu::ibl::EnvironmentMap::from_asset;
    is_clone::<khora_data::gpu::ibl::EnvironmentMap>();
    is_debug::<khora_data::gpu::ibl::EnvironmentMap>();
    is_default::<khora_data::gpu::ibl::EnvironmentMap>();
    let _ = type_name::<khora_data::gpu::ibl::IblBaker>();
    let _ = type_name::<khora_data::gpu::IblBaker>();
    let _ = type_name::<khora_data::IblBaker>();
    same_type(
        PhantomData::<khora_data::gpu::IblBaker>,
        PhantomData::<khora_data::gpu::ibl::IblBaker>,
    );
    same_type(
        PhantomData::<khora_data::IblBaker>,
        PhantomData::<khora_data::gpu::ibl::IblBaker>,
    );
    let _ = khora_data::gpu::ibl::IblBaker::new;
    let _ = khora_data::gpu::ibl::IblBaker::is_baked;
    let _ = khora_data::gpu::ibl::IblBaker::wait_for_environment;
    let _ = khora_data::gpu::ibl::IblBaker::ensure_baked;
    let _ = khora_data::gpu::ibl::IblBaker::bindings;
    is_default::<khora_data::gpu::ibl::IblBaker>();
}

#[test]
fn module_texture_and_material_residency_paths_resolve() {
    type Texture = khora_data::residency::TextureOnGpu;
    type Material = khora_data::residency::MaterialOnGpu;
    let _ = type_name::<Texture>();
    let _ = type_name::<Material>();
    let _ = khora_data::residency::run_residency_off_frame::<Texture>;
    let _ = khora_data::residency::run_residency_off_frame::<Material>;
    let _ = |copy: khora_data::residency::GpuTexture| (copy.texture, copy.view, copy.format);
    is_copy::<khora_data::residency::GpuTexture>();
    is_debug::<khora_data::residency::GpuTexture>();
    is_eq::<khora_data::residency::GpuTexture>();
    let _ = [
        khora_data::residency::TextureForm::Linear,
        khora_data::residency::TextureForm::Srgb,
        khora_data::residency::TextureForm::Normal,
    ];
    same_type(
        PhantomData::<<Texture as khora_core::residency::Residency>::Form>,
        PhantomData::<khora_data::residency::TextureForm>,
    );
    same_type(
        PhantomData::<<Texture as khora_core::residency::Residency>::Target<'static>>,
        PhantomData::<khora_data::residency::TextureReach<'static>>,
    );
    let _ = |reach: khora_data::residency::TextureReach<'static>| (reach.device, reach.pipelines);
    same_type(
        PhantomData::<<Material as khora_core::residency::Residency>::Target<'static>>,
        PhantomData::<khora_data::residency::MaterialProjector<'static>>,
    );
    let _ = |projector: khora_data::residency::MaterialProjector<'static>| {
        (
            projector.device,
            projector.pipelines,
            projector.sampler,
            projector.copies,
        )
    };
}

#[test]
fn module_residency_paths_still_resolve() {
    type Mesh = khora_data::residency::MeshOnGpu;
    type GpuRequest = khora_data::residency::CopyRequest<khora_data::gpu::Gpu>;
    let _ = type_name::<khora_data::residency::MeshOnGpu>();
    let _ = khora_data::residency::run_residency::<Mesh>;
    let _ = khora_data::residency::named_since;
    let _ = type_name::<khora_data::residency::ResidencyLedger<Mesh>>();
    is_default::<khora_data::residency::ResidencyLedger<Mesh>>();
    let _ = khora_data::residency::ResidencyLedger::<Mesh>::retired_count;
    let _ = khora_data::residency::ResidencyLedger::<Mesh>::is_waiting;
    let _ = khora_data::residency::ResidencyLedger::<Mesh>::depends_on;
    let _ = type_name::<khora_data::residency::MadeFrom<Mesh>>();
    is_default::<khora_data::residency::MadeFrom<Mesh>>();
    let _: khora_data::residency::MadeWith = Vec::new();
    let _ = type_name::<khora_data::residency::ResidencyRegistration>();
    let _ = khora_data::residency::ResidencyRegistration::of::<Mesh>;
    let _ = khora_data::residency::ResidencyRegistration::in_order;
    let _ = khora_data::residency::ResidencyRegistration::named;
    let _ = khora_data::residency::ResidencyRegistration::dependency_of_kind;
    let _ = khora_data::residency::ResidencyRegistration::dependents;
    let _ = khora_data::residency::ResidencyRegistration::wanted_as_dependency;
    let _ = |registration: &khora_data::residency::ResidencyRegistration| {
        (
            registration.name,
            registration.source_kind,
            registration.wanted,
            registration.after,
            registration.copies,
        )
    };
    let _ = <dyn khora_data::residency::ResidencyCopies>::free_retired;
    let _ = <dyn khora_data::residency::ResidencyCopies>::unwanted;
    let _ = <dyn khora_data::residency::ResidencyCopies>::evict_copy;
    let _ = <dyn khora_data::residency::ResidencyCopies>::holds_made_from;
    let _ = <dyn khora_data::residency::ResidencyCopies>::settled;
    let _ = <dyn khora_data::residency::ResidencyCopies>::copy_generation;
    let _ = <dyn khora_data::residency::ResidencyCopies>::ask;
    let _ = <dyn khora_data::residency::ResidencyCopies>::depends_on;
    let _ = <dyn khora_data::residency::ResidencyCopies>::copy_arrivals;
    let _ = [
        khora_data::residency::Wanted::Named,
        khora_data::residency::Wanted::Dependency,
        khora_data::residency::Wanted::NamedBy(&["UiImage"]),
    ];
    let _ = type_name::<khora_data::residency::UiImageRect>();
    let _ = |copy: khora_data::residency::UiImageRect| (copy.rect, copy.page);
    is_copy::<khora_data::residency::UiImageRect>();
    is_debug::<khora_data::residency::UiImageRect>();
    is_copy::<khora_data::residency::Wanted>();
    is_debug::<khora_data::residency::Wanted>();
    is_eq::<khora_data::residency::Wanted>();
    let _ = khora_data::assets::Assets::<khora_data::assets::SoundData>::generation;
    let _ = khora_data::AssetStore::ledger::<khora_data::residency::ResidencyLedger<Mesh>>;
    let _ = type_name::<khora_data::gpu::Gpu>();
    let _: khora_core::residency::DeviceClass =
        <khora_data::gpu::Gpu as khora_data::residency::CopyDevice>::CLASS;
    same_type(
        PhantomData::<<khora_data::gpu::Gpu as khora_data::residency::CopyDevice>::Reach<'static>>,
        PhantomData::<khora_data::gpu::GpuReach<'static>>,
    );
    let _ =
        |reach: khora_data::gpu::GpuReach<'static>| (reach.device, reach.pipelines, reach.samplers);
    is_copy::<khora_data::gpu::GpuReach<'static>>();
    let _ = type_name::<GpuRequest>();
    let _ = |request: GpuRequest| {
        (
            request.uuid,
            request.residency,
            request.generation,
            request.with,
        )
    };
    let _ = GpuRequest::channel;
    let _ = GpuRequest::make;
    is_clone::<GpuRequest>();
    is_debug::<GpuRequest>();
    let _: usize = khora_data::residency::COPY_BACKLOG;
}

/// Names every item a residency made off the frame reaches.
#[expect(
    dead_code,
    reason = "type-checked over any residency made off the frame, never called"
)]
fn made_off_frame_items<R: khora_data::residency::MadeOffFrame>() {
    let _ = <R as khora_data::residency::MadeOffFrame>::copy_target;
    let _ = khora_data::residency::run_residency_off_frame::<R>;
    let _ = khora_data::residency::CopyRequest::<R::Device>::of::<R>;
}

#[test]
fn module_scene_material_registration_paths_still_resolve() {
    let _ = type_name::<khora_data::scene::material_registration::MaterialToRecordFn>();
    same_type(
        PhantomData::<khora_data::scene::MaterialToRecordFn>,
        PhantomData::<khora_data::scene::material_registration::MaterialToRecordFn>,
    );
    let _ = type_name::<khora_data::scene::material_registration::MaterialStageFn>();
    same_type(
        PhantomData::<khora_data::scene::MaterialStageFn>,
        PhantomData::<khora_data::scene::material_registration::MaterialStageFn>,
    );
    let _ = khora_data::scene::material_to_record;
    let _ = khora_data::scene::material_from_record;
    let _ = |none: std::iter::Empty<&khora_data::scene::MaterialRegistration>| {
        khora_data::scene::check_material_shapes(none)
    };
    let _ = type_name::<khora_data::scene::material_registration::MaterialRegistration>();
    same_type(
        PhantomData::<khora_data::scene::MaterialRegistration>,
        PhantomData::<khora_data::scene::material_registration::MaterialRegistration>,
    );
    let _ = material_registration_fields
        as fn(&khora_data::scene::material_registration::MaterialRegistration);
    same_item(
        &khora_data::scene::material_to_json,
        &khora_data::scene::material_registration::material_to_json,
    );
    same_item(
        &khora_data::scene::material_from_json,
        &khora_data::scene::material_registration::material_from_json,
    );
}

#[test]
fn module_physics_paths_still_resolve() {
    let _ = type_name::<khora_data::physics::collision::CollisionPair>();
    let _ = type_name::<khora_data::physics::CollisionPair>();
    same_type(
        PhantomData::<khora_data::physics::CollisionPair>,
        PhantomData::<khora_data::physics::collision::CollisionPair>,
    );
    let _ = collision_pair_fields as fn(&khora_data::physics::collision::CollisionPair);
    is_clone::<khora_data::physics::collision::CollisionPair>();
    is_copy::<khora_data::physics::collision::CollisionPair>();
    is_debug::<khora_data::physics::collision::CollisionPair>();
    is_eq::<khora_data::physics::collision::CollisionPair>();
    is_partial_eq::<khora_data::physics::collision::CollisionPair>();
    let _ = type_name::<khora_data::physics::collision::CollisionPairs>();
    let _ = type_name::<khora_data::physics::CollisionPairs>();
    same_type(
        PhantomData::<khora_data::physics::CollisionPairs>,
        PhantomData::<khora_data::physics::collision::CollisionPairs>,
    );
    let _ = collision_pairs_fields as fn(&khora_data::physics::collision::CollisionPairs);
    is_clone::<khora_data::physics::collision::CollisionPairs>();
    is_debug::<khora_data::physics::collision::CollisionPairs>();
    is_default::<khora_data::physics::collision::CollisionPairs>();
}

#[test]
fn module_render_paths_still_resolve() {
    let _ = type_name::<khora_data::render::EditorViewportOverride>();
    let _ = khora_data::render::EditorViewportOverride::new;
    let _ = khora_data::render::EditorViewportOverride::set;
    let _ = khora_data::render::EditorViewportOverride::get;
    let _ = khora_data::render::EditorViewportOverride::clear;
    is_clone::<khora_data::render::EditorViewportOverride>();
    is_default::<khora_data::render::EditorViewportOverride>();
    let _ = khora_data::render::submit_frame_graph;
    let _ = type_name::<khora_data::render::FrameGraph>();
    let _ = khora_data::render::FrameGraph::new;
    let _ = khora_data::render::FrameGraph::add_pass;
    let _ = khora_data::render::FrameGraph::len;
    let _ = khora_data::render::FrameGraph::is_empty;
    let _ = khora_data::render::FrameGraph::clear;
    let _ = khora_data::render::FrameGraph::compile;
    is_default::<khora_data::render::FrameGraph>();
    let _ = type_name::<khora_data::render::GizmoPassSlot>();
    let _ = gizmo_pass_slot_fields as fn(&khora_data::render::GizmoPassSlot);
    is_default::<khora_data::render::GizmoPassSlot>();
    let _ = type_name::<khora_data::render::GridPassSlot>();
    let _ = grid_pass_slot_fields as fn(&khora_data::render::GridPassSlot);
    is_default::<khora_data::render::GridPassSlot>();
    let _ = type_name::<khora_data::render::WireframePassSlot>();
    let _ = wireframe_pass_slot_fields as fn(&khora_data::render::WireframePassSlot);
    is_default::<khora_data::render::WireframePassSlot>();
    let _ = type_name::<khora_data::render::PassContribution>();
    let _ = pass_contribution_fields as fn(&khora_data::render::PassContribution);
    let _ = type_name::<khora_data::render::PassDescriptor>();
    let _ = pass_descriptor_fields as fn(&khora_data::render::PassDescriptor);
    let _ = khora_data::render::PassDescriptor::new;
    let _ = khora_data::render::PassDescriptor::reads;
    let _ = khora_data::render::PassDescriptor::writes;
    is_clone::<khora_data::render::PassDescriptor>();
    is_debug::<khora_data::render::PassDescriptor>();
    let _ = type_name::<khora_data::render::ResourceId>();
    let _ = resource_id_variants as fn(&khora_data::render::ResourceId);
    is_clone::<khora_data::render::ResourceId>();
    is_copy::<khora_data::render::ResourceId>();
    is_debug::<khora_data::render::ResourceId>();
    is_eq::<khora_data::render::ResourceId>();
    is_hash::<khora_data::render::ResourceId>();
    is_partial_eq::<khora_data::render::ResourceId>();
    let _ = type_name::<khora_data::render::ScenePassSlot>();
    let _ = scene_pass_slot_fields as fn(&khora_data::render::ScenePassSlot);
    is_default::<khora_data::render::ScenePassSlot>();
    let _ = type_name::<khora_data::render::SharedFrameGraph>();
    let _ = type_name::<khora_data::render::GizmoView>();
    let _ = khora_data::render::GizmoView
        as fn(khora_data::render::GizmoFrame) -> khora_data::render::GizmoView;
    let _ = type_name::<khora_data::render::GridView>();
    let _ = khora_data::render::GridView
        as fn(khora_data::render::GridConfig) -> khora_data::render::GridView;
    let _ = type_name::<khora_data::render::WireframeView>();
    let _ = khora_data::render::WireframeView
        as fn(khora_data::render::WireframeConfig) -> khora_data::render::WireframeView;
    let _ = type_name::<khora_data::render::SkyboxPassSlot>();
    let _ = skybox_pass_slot_fields as fn(&khora_data::render::SkyboxPassSlot);
    is_default::<khora_data::render::SkyboxPassSlot>();
    let _ = type_name::<khora_data::render::TransparentPassSlot>();
    let _ = transparent_pass_slot_fields as fn(&khora_data::render::TransparentPassSlot);
    is_default::<khora_data::render::TransparentPassSlot>();
    let _ = type_name::<khora_data::render::UiPassSlot>();
    let _ = ui_pass_slot_fields as fn(&khora_data::render::UiPassSlot);
    is_default::<khora_data::render::UiPassSlot>();
    let _ = type_name::<khora_data::render::GizmoFrame>();
    let _ = gizmo_frame_fields as fn(&khora_data::render::GizmoFrame);
    let _ = khora_data::render::GizmoFrame::is_empty;
    let _ = khora_data::render::GizmoFrame::len;
    let _ = khora_data::render::GizmoFrame::clear;
    is_clone::<khora_data::render::GizmoFrame>();
    is_debug::<khora_data::render::GizmoFrame>();
    is_default::<khora_data::render::GizmoFrame>();
    let _ = type_name::<khora_data::render::GridConfig>();
    let _ = grid_config_fields as fn(&khora_data::render::GridConfig);
    is_clone::<khora_data::render::GridConfig>();
    is_debug::<khora_data::render::GridConfig>();
    is_default::<khora_data::render::GridConfig>();
    let _ = type_name::<khora_data::render::WireframeConfig>();
    let _ = wireframe_config_fields as fn(&khora_data::render::WireframeConfig);
    is_clone::<khora_data::render::WireframeConfig>();
    is_debug::<khora_data::render::WireframeConfig>();
    is_default::<khora_data::render::WireframeConfig>();
    let _ = type_name::<khora_data::render::ExtractedLight>();
    let _ = extracted_light_fields as fn(&khora_data::render::ExtractedLight);
    is_clone::<khora_data::render::ExtractedLight>();
    is_debug::<khora_data::render::ExtractedLight>();
    let _ = type_name::<khora_data::render::ExtractedMesh>();
    let _ = extracted_mesh_fields as fn(&khora_data::render::ExtractedMesh);
    is_clone::<khora_data::render::ExtractedMesh>();
    let _ = type_name::<khora_data::render::ExtractedView>();
    let _ = extracted_view_fields as fn(&khora_data::render::ExtractedView);
    is_clone::<khora_data::render::ExtractedView>();
    is_debug::<khora_data::render::ExtractedView>();
    let _ = type_name::<khora_data::render::RenderWorld>();
    let _ = render_world_fields as fn(&khora_data::render::RenderWorld);
    let _ = khora_data::render::RenderWorld::new;
    let _ = khora_data::render::RenderWorld::clear;
    let _ = khora_data::render::RenderWorld::directional_light_count;
    let _ = khora_data::render::RenderWorld::point_light_count;
    let _ = khora_data::render::RenderWorld::spot_light_count;
    is_clone::<khora_data::render::RenderWorld>();
    is_default::<khora_data::render::RenderWorld>();
    let _ = type_name::<khora_data::render::ShadowResult>();
    let _ = khora_data::render::extract_active_camera_view;
    let _ = khora_data::render::primary_view;
    let _ = khora_data::render::target_aspect;
    let _: f32 = khora_data::render::FALLBACK_ASPECT;
}

fn record_error_fields(x: &khora_data::scene::record::RecordError) {
    let _ = (&x.0,);
}

fn record_variants(x: &khora_data::scene::record::Record) {
    match x {
        khora_data::scene::record::Record::Unit => {}
        khora_data::scene::record::Record::Bool(..) => {}
        khora_data::scene::record::Record::I64(..) => {}
        khora_data::scene::record::Record::U64(..) => {}
        khora_data::scene::record::Record::F32(..) => {}
        khora_data::scene::record::Record::F64(..) => {}
        khora_data::scene::record::Record::Decimal(..) => {}
        khora_data::scene::record::Record::Char(..) => {}
        khora_data::scene::record::Record::Str(..) => {}
        khora_data::scene::record::Record::Bytes(..) => {}
        khora_data::scene::record::Record::None => {}
        khora_data::scene::record::Record::Some(..) => {}
        khora_data::scene::record::Record::Seq(..) => {}
        khora_data::scene::record::Record::Map(..) => {}
        khora_data::scene::record::Record::UnitStruct { name } => {
            let _ = name;
        }
        khora_data::scene::record::Record::Struct { name, fields } => {
            let _ = (name, fields);
        }
        khora_data::scene::record::Record::TupleStruct { name, fields } => {
            let _ = (name, fields);
        }
        khora_data::scene::record::Record::Newtype { name, value } => {
            let _ = (name, value);
        }
        khora_data::scene::record::Record::Variant {
            enum_name,
            variant,
            payload,
        } => {
            let _ = (enum_name, variant, payload);
        }
        khora_data::scene::record::Record::Entity(..) => {}
        khora_data::scene::record::Record::Asset(..) => {}
    }
}

fn variant_payload_variants(x: &khora_data::scene::record::VariantPayload) {
    match x {
        khora_data::scene::record::VariantPayload::Unit => {}
        khora_data::scene::record::VariantPayload::Newtype(..) => {}
        khora_data::scene::record::VariantPayload::Tuple(..) => {}
        khora_data::scene::record::VariantPayload::Struct(..) => {}
    }
}

fn entity_ref_variants(x: &khora_data::scene::record::EntityRef) {
    match x {
        khora_data::scene::record::EntityRef::Id(..) => {}
        khora_data::scene::record::EntityRef::Outside => {}
    }
}

fn load_report_fields(x: &khora_data::scene::record::LoadReport) {
    let _ = (&x.entries,);
}

fn report_entry_fields(x: &khora_data::scene::record::ReportEntry) {
    let _ = (&x.entity, &x.component, &x.path, &x.kind);
}

fn report_kind_variants(x: &khora_data::scene::record::ReportKind) {
    match x {
        khora_data::scene::record::ReportKind::Defaulted => {}
        khora_data::scene::record::ReportKind::Dropped => {}
        khora_data::scene::record::ReportKind::Renamed { from } => {
            let _ = from;
        }
        khora_data::scene::record::ReportKind::Widened => {}
        khora_data::scene::record::ReportKind::Retired => {}
        khora_data::scene::record::ReportKind::NotSaved => {}
        khora_data::scene::record::ReportKind::DeadReference => {}
        khora_data::scene::record::ReportKind::RemovedFromScene => {}
        khora_data::scene::record::ReportKind::Unusable { message } => {
            let _ = message;
        }
        khora_data::scene::record::ReportKind::NotLoaded { reason } => {
            let _ = reason;
        }
        khora_data::scene::record::ReportKind::BothChanged => {}
        khora_data::scene::record::ReportKind::MergeRefused => {}
        khora_data::scene::record::ReportKind::WrittenWhole { reason } => {
            let _: &String = reason;
        }
        khora_data::scene::record::ReportKind::Directed { directive } => {
            let _: &String = directive;
        }
        khora_data::scene::record::ReportKind::DirectiveUnmet { directive, reason } => {
            let _: [&String; 2] = [directive, reason];
        }
    }
}

fn reference_writer_trait_items<W: khora_data::scene::record::ReferenceWriter + ?Sized>() {
    let _ = <W as khora_data::scene::record::ReferenceWriter>::write_entity;
    let _ = <W as khora_data::scene::record::ReferenceWriter>::write_session_only;
}

fn reference_reader_trait_items<R: khora_data::scene::record::ReferenceReader + ?Sized>() {
    let _ = <R as khora_data::scene::record::ReferenceReader>::read_entity;
    let _ = <R as khora_data::scene::record::ReferenceReader>::read_session_only;
}

#[test]
fn module_scene_record_paths_still_resolve() {
    let _ = type_name::<khora_data::scene::record::Record>();
    let _ = record_variants as fn(&khora_data::scene::record::Record);
    is_debug::<khora_data::scene::record::Record>();
    is_clone::<khora_data::scene::record::Record>();
    is_partial_eq::<khora_data::scene::record::Record>();
    let _ = type_name::<khora_data::scene::record::VariantPayload>();
    let _ = variant_payload_variants as fn(&khora_data::scene::record::VariantPayload);
    is_debug::<khora_data::scene::record::VariantPayload>();
    is_clone::<khora_data::scene::record::VariantPayload>();
    is_partial_eq::<khora_data::scene::record::VariantPayload>();
    let _ = type_name::<khora_data::scene::record::EntityRef>();
    let _ = entity_ref_variants as fn(&khora_data::scene::record::EntityRef);
    is_debug::<khora_data::scene::record::EntityRef>();
    is_clone::<khora_data::scene::record::EntityRef>();
    is_copy::<khora_data::scene::record::EntityRef>();
    is_eq::<khora_data::scene::record::EntityRef>();
    is_hash::<khora_data::scene::record::EntityRef>();
    let _ = type_name::<khora_data::scene::record::RecordError>();
    let _ = record_error_fields as fn(&khora_data::scene::record::RecordError);
    is_debug::<khora_data::scene::record::RecordError>();
    is_clone::<khora_data::scene::record::RecordError>();
    is_partial_eq::<khora_data::scene::record::RecordError>();
    is_display::<khora_data::scene::record::RecordError>();
    is_error::<khora_data::scene::record::RecordError>();
    let _ = type_name::<khora_data::scene::record::LoadReport>();
    let _ = load_report_fields as fn(&khora_data::scene::record::LoadReport);
    let _ = khora_data::scene::record::LoadReport::is_clean;
    is_debug::<khora_data::scene::record::LoadReport>();
    is_clone::<khora_data::scene::record::LoadReport>();
    is_default::<khora_data::scene::record::LoadReport>();
    is_partial_eq::<khora_data::scene::record::LoadReport>();
    let _ = type_name::<khora_data::scene::record::ReportEntry>();
    let _ = report_entry_fields as fn(&khora_data::scene::record::ReportEntry);
    is_debug::<khora_data::scene::record::ReportEntry>();
    is_clone::<khora_data::scene::record::ReportEntry>();
    is_partial_eq::<khora_data::scene::record::ReportEntry>();
    let _ = type_name::<khora_data::scene::record::ReportKind>();
    let _ = report_kind_variants as fn(&khora_data::scene::record::ReportKind);
    is_debug::<khora_data::scene::record::ReportKind>();
    is_clone::<khora_data::scene::record::ReportKind>();
    is_partial_eq::<khora_data::scene::record::ReportKind>();
    reference_writer_trait_items::<dyn khora_data::scene::record::ReferenceWriter>();
    reference_reader_trait_items::<dyn khora_data::scene::record::ReferenceReader>();
    let _ = khora_data::scene::record::to_record::<khora_core::ecs::entity::EntityId>;
    let _ = khora_data::scene::record::from_record::<khora_core::ecs::entity::EntityId>;
    let _ = khora_data::scene::record::resolve::<khora_core::ecs::entity::EntityId>;
    let _ = khora_data::scene::record::unusable_entries;
}

fn scene_record_fields(x: &khora_data::scene::SceneRecord) {
    let _ = (&x.entities, &x.pages);
}

fn page_record_fields(x: &khora_data::scene::PageRecord) {
    let _ = (&x.components, &x.rows, &x.columns);
}

fn applied_fields(x: &khora_data::scene::Applied) {
    let _ = (&x.entities, &x.report);
}

fn load_failure_fields(x: &khora_data::scene::LoadFailure) {
    let _ = (&x.message, &x.report, &x.missing);
}

fn identity_variants(x: &khora_data::scene::Identity) {
    match x {
        khora_data::scene::Identity::Keep => {}
        khora_data::scene::Identity::Fresh => {}
    }
}

fn save_error_variants(x: &khora_data::scene::SaveError) {
    match x {
        khora_data::scene::SaveError::Component { component, error } => {
            let _ = (component, error);
        }
        khora_data::scene::SaveError::Encoding(..) => {}
        khora_data::scene::SaveError::NoSuchEntity(..) => {}
        khora_data::scene::SaveError::Unguarded(..) => {}
        khora_data::scene::SaveError::Level(..) => {}
        khora_data::scene::SaveError::Base(..) => {}
        khora_data::scene::SaveError::Stamp(..) => {}
        khora_data::scene::SaveError::Zone { zone, why } => {
            let _: (&khora_core::ecs::ZoneId, &String) = (zone, why);
        }
        khora_data::scene::SaveError::Section { name, why } => {
            let _: [&String; 2] = [name, why];
        }
    }
}

fn encoding_error_fields(x: &khora_data::scene::EncodingError) {
    let _ = (&x.0,);
}

fn retired_component_fields(x: &khora_data::scene::RetiredComponent) {
    let _ = (&x.name,);
}

fn scene_encoding_trait_items<E: khora_data::scene::SceneEncoding + ?Sized>() {
    let _ = <E as khora_data::scene::SceneEncoding>::id;
    let _ = <E as khora_data::scene::SceneEncoding>::encode;
    let _ = <E as khora_data::scene::SceneEncoding>::decode;
}

fn is_serialize<T: serde::Serialize + ?Sized>() {}
fn is_deserialize_owned<T: serde::de::DeserializeOwned>() {}

#[test]
fn module_scene_records_paths_still_resolve() {
    let _ = type_name::<khora_data::scene::SceneRecord>();
    let _ = scene_record_fields as fn(&khora_data::scene::SceneRecord);
    let _ = type_name::<khora_data::scene::PageRecord>();
    let _ = type_name::<khora_data::scene::scene_record::PageRecord>();
    let _ = page_record_fields as fn(&khora_data::scene::PageRecord);
    is_debug::<khora_data::scene::PageRecord>();
    is_clone::<khora_data::scene::PageRecord>();
    is_partial_eq::<khora_data::scene::PageRecord>();
    let _ = khora_data::scene::component_to_record;
    is_debug::<khora_data::scene::SceneRecord>();
    is_clone::<khora_data::scene::SceneRecord>();
    is_default::<khora_data::scene::SceneRecord>();
    is_partial_eq::<khora_data::scene::SceneRecord>();
    is_serialize::<khora_data::scene::SceneRecord>();
    is_deserialize_owned::<khora_data::scene::SceneRecord>();
    is_serialize::<khora_data::scene::record::Record>();
    is_deserialize_owned::<khora_data::scene::record::Record>();

    let _ = khora_data::scene::capture_world;
    let _ = khora_data::scene::capture_subtree;
    let _ = type_name::<khora_data::scene::SaveError>();
    let _ = save_error_variants as fn(&khora_data::scene::SaveError);
    is_debug::<khora_data::scene::SaveError>();
    is_clone::<khora_data::scene::SaveError>();
    is_partial_eq::<khora_data::scene::SaveError>();
    is_display::<khora_data::scene::SaveError>();
    is_error::<khora_data::scene::SaveError>();

    let _ = khora_data::scene::apply;
    let _ = type_name::<khora_data::scene::Identity>();
    let _ = identity_variants as fn(&khora_data::scene::Identity);
    is_debug::<khora_data::scene::Identity>();
    is_copy::<khora_data::scene::Identity>();
    is_eq::<khora_data::scene::Identity>();
    let _ = type_name::<khora_data::scene::Applied>();
    let _ = applied_fields as fn(&khora_data::scene::Applied);
    is_debug::<khora_data::scene::Applied>();
    is_clone::<khora_data::scene::Applied>();
    is_partial_eq::<khora_data::scene::Applied>();
    let _ = type_name::<khora_data::scene::LoadFailure>();
    let _ = load_failure_fields as fn(&khora_data::scene::LoadFailure);
    let _: fn(String) -> khora_data::scene::LoadFailure = khora_data::scene::LoadFailure::new;
    let _: fn(khora_core::asset::AssetUUID, String) -> khora_data::scene::LoadFailure =
        khora_data::scene::LoadFailure::of_missing;
    is_debug::<khora_data::scene::LoadFailure>();
    is_clone::<khora_data::scene::LoadFailure>();
    is_partial_eq::<khora_data::scene::LoadFailure>();
    is_display::<khora_data::scene::LoadFailure>();
    is_error::<khora_data::scene::LoadFailure>();

    let _ = type_name::<dyn khora_data::scene::SceneEncoding>();
    scene_encoding_trait_items::<dyn khora_data::scene::SceneEncoding>();
    scene_encoding_trait_items::<khora_data::scene::CompactEncoding>();
    scene_encoding_trait_items::<khora_data::scene::TextEncoding>();
    scene_encoding_trait_items::<khora_data::scene::MsgPackEncoding>();
    let _ = type_name::<khora_data::scene::EncodingError>();
    let _ = encoding_error_fields as fn(&khora_data::scene::EncodingError);
    is_debug::<khora_data::scene::EncodingError>();
    is_clone::<khora_data::scene::EncodingError>();
    is_partial_eq::<khora_data::scene::EncodingError>();
    is_display::<khora_data::scene::EncodingError>();
    is_error::<khora_data::scene::EncodingError>();

    let _ = type_name::<khora_data::scene::RetiredComponent>();
    let _ = retired_component_fields as fn(&khora_data::scene::RetiredComponent);
    is_debug::<khora_data::scene::RetiredComponent>();
    is_copy::<khora_data::scene::RetiredComponent>();
    let _ = khora_data::scene::is_retired;
}

#[test]
fn module_scene_save_paths_still_resolve() {
    type Of<'a, L, S> = fn(
        &'a khora_data::ecs::World,
        L,
        &'a khora_data::scene::SceneRecord,
        &'a dyn khora_data::scene::StampSource,
    ) -> Result<S, khora_data::scene::SaveError>;

    let _ = type_name::<khora_data::flow::ScriptArrival>();
    same_type(
        PhantomData::<khora_data::flow::ScriptArrival>,
        PhantomData::<khora_data::flow::script::ScriptArrival>,
    );
    let _ = script_arrival_fields as fn(&khora_data::flow::ScriptArrival);
    is_clone::<khora_data::flow::ScriptArrival>();
    is_debug::<khora_data::flow::ScriptArrival>();
    is_partial_eq::<khora_data::flow::ScriptArrival>();

    let _ = type_name::<khora_data::scene::SaveRecord>();
    same_type(
        PhantomData::<khora_data::scene::SaveRecord>,
        PhantomData::<khora_data::scene::save::SaveRecord>,
    );
    let _ = save_record_fields as fn(&khora_data::scene::SaveRecord);
    is_clone::<khora_data::scene::SaveRecord>();
    is_debug::<khora_data::scene::SaveRecord>();
    is_partial_eq::<khora_data::scene::SaveRecord>();
    let _ = imprint_record_fields as fn(&khora_data::scene::ImprintRecord);
    let _ = outline_fields as fn(&khora_data::scene::Outline);
    let _: Of<'_, Option<khora_core::asset::AssetUUID>, khora_data::scene::SaveRecord> =
        khora_data::scene::capture_save;
    let _: Of<'_, khora_core::asset::AssetUUID, _> = khora_data::scene::capture_save_reporting;
    let _ = khora_data::scene::compose;
    let _ = khora_data::scene::compose_reporting;
    let _ = khora_data::scene::collapse;
    let _ = khora_data::scene::collapse_reporting;
    let _: fn(
        &mut khora_data::ecs::World,
        std::sync::Arc<khora_data::scene::SceneRecord>,
    ) -> Result<khora_data::scene::Prepared, khora_data::scene::LoadFailure> =
        khora_data::scene::prepare_game;
    let _ = khora_data::scene::write_save_file;
    let _ = khora_data::scene::read_save_file;
    let _ = scene_file_read_error_save_variants as fn(&khora_data::scene::SceneFileReadError);
    let _ = khora_data::scene::ComponentRegistration::is_resumed;
}

fn sheet_key_variants(x: khora_data::scene::SheetKey) -> Option<khora_core::ecs::ZoneId> {
    match x {
        khora_data::scene::SheetKey::Game => None,
        khora_data::scene::SheetKey::Zone(zone) => Some(zone),
        khora_data::scene::SheetKey::Away(place) => {
            let _: u32 = place;
            None
        }
    }
}

fn save_open_error_variants(x: &khora_data::scene::SaveOpenError) {
    match x {
        khora_data::scene::SaveOpenError::Read(error) => {
            let _: &khora_data::scene::SceneFileReadError = error;
        }
        khora_data::scene::SaveOpenError::OtherLevel { saved, loaded } => {
            let _: [&Option<khora_core::asset::AssetUUID>; 2] = [saved, loaded];
        }
        khora_data::scene::SaveOpenError::Load(failure) => {
            let _: &khora_data::scene::LoadFailure = failure;
        }
    }
}

#[test]
fn every_path_to_a_saved_game_is_public() {
    use khora_core::scene::SceneFile;
    use khora_data::scene::{save, saving, SaveFile, SheetKey};
    same_type(PhantomData::<SaveFile>, PhantomData::<save::SaveFile>);
    is_clone::<SaveFile>();
    is_debug::<SaveFile>();
    is_default::<SaveFile>();
    is_partial_eq::<SaveFile>();
    let _ = |x: &SaveFile| {
        let _ = (&x.level, &x.zones, &x.names, &x.active, &x.met);
        let _: &Vec<std::sync::Arc<khora_data::scene::Away>> = &x.away;
    };
    let _: fn(&SceneFile) -> Result<SaveFile, khora_data::scene::SceneFileReadError> =
        SaveFile::read;
    let _: fn(&SaveFile) -> SceneFile = SaveFile::to_file;
    let _: fn(&SaveFile, SheetKey) -> Option<&SceneFile> = SaveFile::sheet;
    let _: fn(&mut SaveFile, SheetKey, SceneFile) = SaveFile::set_sheet;
    let _: &str = khora_data::scene::SAVE_ENCODING_ID;

    let _ = sheet_key_variants as fn(SheetKey) -> Option<khora_core::ecs::ZoneId>;
    is_copy::<SheetKey>();
    is_eq::<SheetKey>();
    is_debug::<SheetKey>();
    is_display::<SheetKey>();
    let _ = |x: &khora_data::scene::SavedZone| {
        let _ = (&x.zone, &x.level, &x.is_open, &x.names, &x.asleep);
        let _: &Vec<khora_core::ecs::PersistentId> = &x.guests;
    };
    is_clone::<khora_data::scene::SavedZone>();
    is_eq::<khora_data::scene::SavedZone>();
    is_debug::<khora_data::scene::SavedZone>();

    let _ = |x: &khora_data::scene::GameZones| {
        let _ = (&x.open, &x.closed, &x.met);
        let _: &Vec<std::sync::Arc<khora_data::scene::Away>> = &x.away;
        let _: &Vec<khora_core::asset::AssetUUID> = &x.without;
        let _: &Option<std::collections::BTreeSet<String>> = &x.directives;
    };
    is_clone::<khora_data::scene::GameZones>();
    is_default::<khora_data::scene::GameZones>();
    let _ = |x: &khora_data::scene::OpenZone| {
        let _ = (&x.zone, &x.level, &x.file);
    };
    is_clone::<khora_data::scene::OpenZone>();

    let _ = |x: &khora_data::scene::GameToSave<'_>| {
        let _ = (x.world, x.level, x.zones);
        let _: &dyn khora_data::scene::LevelSource = x.levels;
    };
    let _ = khora_data::scene::write_game;
    let _ = |x: &khora_data::scene::GameToOpen<'_>| {
        let _ = (x.save, x.level, x.levels);
        let _: &[khora_core::asset::AssetUUID] = x.without;
    };
    let _ = khora_data::scene::prepare_save_with;
    let _ = save_open_error_variants as fn(&khora_data::scene::SaveOpenError);
    is_clone::<khora_data::scene::SaveOpenError>();
    is_partial_eq::<khora_data::scene::SaveOpenError>();
    is_debug::<khora_data::scene::SaveOpenError>();

    let _ = |x: &saving::GameSave| {
        let _: &Option<saving::GameLevel> = &x.level;
        let _ = (&x.path, &x.goal);
    };
    let _ = |x: &saving::GameLevel| {
        let _ = (&x.id, &x.file);
    };
    let _ = |x: &saving::GameSaveRequest| {
        let _: &khora_data::scene::GameZones = &x.zones;
        let _: &std::sync::Arc<dyn khora_data::scene::LevelSource> = &x.levels;
    };
    let _: fn(&khora_data::ecs::WorldPhoto) -> khora_data::ecs::World =
        khora_data::ecs::WorldPhoto::to_world;
}

/// A section of this test crate, registered through the exported macro.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct ProbeSection {
    count: u32,
}

khora_data::register_save_section!(ProbeSection, "public_paths_probe_section");

#[test]
fn every_path_to_a_section_of_a_save_is_public() {
    use khora_data::scene::{
        save, GameZones, HeldSections, SaveError, SaveFile, SaveSection, SaveSectionRegistration,
        SaveSections, SectionUnread,
    };
    type Bytes = std::collections::BTreeMap<String, Vec<u8>>;
    let named = SaveSectionRegistration::all().map(|registration| registration.name);
    assert!(named.into_iter().any(|name| name == ProbeSection::NAME));
    let _ = |x: &SaveSectionRegistration| {
        let _: fn() -> &'static khora_data::scene::schema::Traced = x.traced;
    };
    let _ = SaveSectionRegistration::of::<ProbeSection>;
    let _ = |none: std::iter::Empty<&SaveSectionRegistration>| -> Result<(), String> {
        khora_data::scene::check_save_sections(none)
    };
    is_default::<SaveSections>();
    let _: fn(&SaveSections, &mut khora_core::Runtime) = SaveSections::adopt;
    let _: fn(&SaveSections) -> HeldSections = SaveSections::now;
    let _: fn(&SaveSections, HeldSections) -> Result<HeldSections, SectionUnread> =
        SaveSections::read;
    let _: fn(&SaveSections, &HeldSections) = SaveSections::put;
    let _: fn(&SaveSections) = SaveSections::reset;
    is_clone::<HeldSections>();
    is_default::<HeldSections>();
    is_debug::<HeldSections>();
    let _: fn(&SaveFile) -> HeldSections = HeldSections::of_file;
    let _: fn(&HeldSections) -> Result<Bytes, SaveError> = HeldSections::to_bytes;
    let _ = |x: &SectionUnread| {
        let _: [&String; 2] = [&x.name, &x.why];
    };
    is_debug::<SectionUnread>();
    is_display::<SectionUnread>();
    is_error::<SectionUnread>();
    let _ = |file: &SaveFile, zones: &GameZones| {
        let _: (&Bytes, &HeldSections) = (&file.sections, &zones.sections);
    };
    same_type(
        PhantomData::<HeldSections>,
        PhantomData::<save::HeldSections>,
    );
    same_type(
        PhantomData::<SaveSections>,
        PhantomData::<save::SaveSections>,
    );
}

#[test]
fn every_path_to_what_left_its_level_is_public() {
    use khora_data::scene::{Away, Prepared};
    let _ = |x: &Away| {
        let _: &Option<khora_core::ecs::ZoneId> = &x.home;
        let _: &khora_core::asset::AssetUUID = &x.level;
        let _: &std::collections::BTreeSet<khora_core::ecs::PersistentId> = &x.ids;
    };
    is_clone::<Away>();
    is_debug::<Away>();
    is_partial_eq::<Away>();
    let _: fn(&Prepared) -> &[std::sync::Arc<Away>] = Prepared::away;
}

#[test]
fn every_path_of_the_save_module_is_public() {
    use khora_data::scene::{save, saving, zone};
    same_type(
        PhantomData::<khora_data::scene::SavedZone>,
        PhantomData::<save::SavedZone>,
    );
    same_type(
        PhantomData::<khora_data::scene::SheetKey>,
        PhantomData::<save::SheetKey>,
    );
    same_type(
        PhantomData::<khora_data::scene::GameZones>,
        PhantomData::<save::GameZones>,
    );
    same_type(
        PhantomData::<khora_data::scene::OpenZone>,
        PhantomData::<save::OpenZone>,
    );
    same_type(
        PhantomData::<khora_data::scene::GameToSave<'static>>,
        PhantomData::<save::GameToSave<'static>>,
    );
    same_type(
        PhantomData::<khora_data::scene::GameToOpen<'static>>,
        PhantomData::<save::GameToOpen<'static>>,
    );
    same_type(
        PhantomData::<khora_data::scene::SaveOpenError>,
        PhantomData::<save::SaveOpenError>,
    );
    let _ = (save::write_game, save::prepare_save_with);
    assert_eq!(save::SAVE_ENCODING_ID, khora_data::scene::SAVE_ENCODING_ID);
    is_copy::<khora_data::scene::GameToSave<'static>>();
    is_copy::<khora_data::scene::GameToOpen<'static>>();

    is_clone::<saving::GameLevel>();
    is_clone::<khora_data::ecs::PageColumn>();
    let _: khora_data::scene::NoLevels = zone::NoLevels;
}

#[test]
fn every_level_source_path_is_public() {
    use khora_data::scene::LevelSource;
    let _: PhantomData<dyn khora_data::scene::zone::LevelSource> = PhantomData::<dyn LevelSource>;
    let _: fn(&dyn LevelSource, khora_core::asset::AssetUUID) -> Result<Vec<u8>, String> =
        |levels, id| levels.level(id);
    let _: fn(&dyn LevelSource, &str) -> Option<khora_core::asset::AssetUUID> =
        |levels, name| levels.level_named(name);
    let _: fn(&dyn LevelSource) -> Result<khora_data::scene::Directives, String> =
        |levels| levels.directives();
    let none = khora_data::scene::NoLevels;
    assert!(none.level(khora_core::asset::AssetUUID::new()).is_err());
}

#[test]
fn every_path_to_a_studios_directives_is_public() {
    use khora_data::scene::{directives, Directive, Directives, SaveFile};
    same_type(
        PhantomData::<Directives>,
        PhantomData::<directives::Directives>,
    );
    same_type(
        PhantomData::<Directive>,
        PhantomData::<directives::Directive>,
    );
    let _: fn(&str) -> Result<Directives, String> = Directives::parse;
    let _: fn(&Directives) -> bool = Directives::is_empty;
    let _: fn(&Directives) -> Vec<&str> = |all| all.names().collect();
    let _: fn(&Directive) -> &str = Directive::name;
    is_clone::<Directives>();
    is_default::<Directives>();
    is_debug::<Directives>();
    let _ = |x: &SaveFile| {
        let _: &std::collections::BTreeSet<String> = &x.directives;
    };
}

#[test]
fn every_zone_path_is_public() {
    same_type(
        PhantomData::<khora_data::scene::ZoneSheet>,
        PhantomData::<khora_data::scene::zone::ZoneSheet>,
    );
    same_type(
        PhantomData::<khora_data::scene::ZoneSheetRequest>,
        PhantomData::<khora_data::scene::zone::ZoneSheetRequest>,
    );
    same_type(
        PhantomData::<khora_data::scene::ZoneOpening<'static>>,
        PhantomData::<khora_data::scene::zone::ZoneOpening<'static>>,
    );
    is_send::<khora_data::scene::ZoneSheet>();
    is_sync::<khora_data::scene::ZoneSheet>();
    let _ = khora_data::scene::ZoneSheet::of;
    let _ = khora_data::scene::ZoneSheet::level;
    let _: fn(&khora_data::scene::ZoneSheet) -> Result<(), String> =
        khora_data::scene::ZoneSheet::write;
    let _ = khora_data::scene::ZoneSheet::is_written;
    let _: fn(&khora_data::scene::ZoneSheet) -> Option<String> =
        khora_data::scene::ZoneSheet::problem;
    let _: fn(&khora_data::scene::ZoneSheet) -> Vec<khora_data::scene::record::ReportEntry> =
        khora_data::scene::ZoneSheet::left_out;
    is_clone::<khora_data::scene::ZoneSheetRequest>();
    is_debug::<khora_data::scene::ZoneSheetRequest>();
    let _ = |request: &khora_data::scene::ZoneSheetRequest| {
        let _ = (&request.zone, &request.entities, &request.sheet);
    };
    let _ = |opening: &khora_data::scene::ZoneOpening<'_>| {
        let _ = (&opening.zone, &opening.file, &opening.sheet, &opening.had);
        let _: &khora_data::ecs::EntityDirectory = opening.directory;
        let _: &khora_core::asset::AssetUUID = &opening.level;
        let _: &[std::sync::Arc<khora_data::scene::Away>] = opening.away;
        let _: &dyn khora_data::scene::LevelSource = opening.levels;
        let _: &[khora_core::asset::AssetUUID] = opening.without;
    };
    let _ = khora_data::scene::prepare_zone_with;
    let _ = |kind: khora_data::scene::loading::LoadKind| match kind {
        khora_data::scene::loading::LoadKind::Zone {
            zone,
            level,
            levels,
        } => Some((zone, level, levels)),
        _ => None,
    };
    let _ = |kind: khora_data::scene::loading::LoadKind| match kind {
        khora_data::scene::loading::LoadKind::Game {
            save,
            level,
            levels,
            without,
        } => Some((save, level, levels, without)),
        _ => None,
    };
}

#[test]
fn every_path_to_what_is_asleep_is_public() {
    use khora_core::ecs::entity::EntityId;
    type Directory = khora_data::ecs::EntityDirectory;
    type World = khora_data::ecs::World;
    type Sheet = khora_data::scene::ZoneSheet;
    type Sweep = khora_data::scene::SleepSweep;
    let _: Directory = Directory::default();
    is_clone::<Directory>();
    is_send::<Directory>();
    is_sync::<Directory>();
    let _: fn(&Directory, khora_core::ecs::PersistentId) -> Option<EntityId> = Directory::entity;
    let _: fn(&Directory, EntityId) -> Option<khora_core::ecs::PersistentId> = Directory::id_of;
    let _: fn(&mut World) -> Directory = World::directory;
    let _: fn(&World, EntityId) -> bool = World::is_asleep;
    let _: fn(&World, khora_core::ecs::PersistentId) -> Option<EntityId> = World::known_as;

    let _: fn(&Sheet) -> Vec<khora_core::ecs::PersistentId> = Sheet::elsewhere;
    let _: fn(&Sheet, &mut World) = Sheet::forget;
    let _: fn(&khora_data::scene::Prepared, &World) -> bool =
        khora_data::scene::Prepared::binds_as_now;

    same_type(
        PhantomData::<Sweep>,
        PhantomData::<khora_data::scene::zone::SleepSweep>,
    );
    is_send::<Sweep>();
    is_sync::<Sweep>();
    let _: fn(&mut World, Vec<std::sync::Arc<Sheet>>) -> Sweep = Sweep::of;
    let _: fn(&Sweep) = Sweep::run;
    let _: fn(&Sweep) -> bool = Sweep::is_done;
    let _: fn(&Sweep, &mut World) -> usize = Sweep::give_back;
}

#[test]
fn module_scene_paths_still_resolve() {
    let _ = type_name::<khora_data::scene::component_registration::ComponentRegistration>();
    let _ = type_name::<khora_data::scene::ComponentRegistration>();
    same_type(
        PhantomData::<khora_data::scene::ComponentRegistration>,
        PhantomData::<khora_data::scene::component_registration::ComponentRegistration>,
    );
    let _ = component_registration_fields
        as fn(&khora_data::scene::component_registration::ComponentRegistration);
    let _ = khora_data::scene::component_registration::registration_of;
    let _ = khora_data::scene::registration_of;
    same_item(
        &khora_data::scene::registration_of,
        &khora_data::scene::component_registration::registration_of,
    );
    let _ = |none: std::iter::Empty<&khora_data::scene::ComponentRegistration>| {
        khora_data::scene::check_component_shapes(none)
    };
    let _ = khora_data::scene::component_registration::provenance_of;
    let _ = khora_data::scene::provenance_of;
    same_item(
        &khora_data::scene::provenance_of,
        &khora_data::scene::component_registration::provenance_of,
    );
    let _ = type_name::<khora_data::scene::shape::ComponentShape>();
    let _ = type_name::<khora_data::scene::ComponentShape>();
    same_type(
        PhantomData::<khora_data::scene::ComponentShape>,
        PhantomData::<khora_data::scene::shape::ComponentShape>,
    );
    let _ = component_shape_variants as fn(&khora_data::scene::shape::ComponentShape);
    let _ = khora_data::scene::shape::ComponentShape::fields;
    is_clone::<khora_data::scene::shape::ComponentShape>();
    is_copy::<khora_data::scene::shape::ComponentShape>();
    is_debug::<khora_data::scene::shape::ComponentShape>();
    is_eq::<khora_data::scene::shape::ComponentShape>();
    is_partial_eq::<khora_data::scene::shape::ComponentShape>();
    let _ = type_name::<khora_data::scene::shape::FieldSchema>();
    let _ = type_name::<khora_data::scene::FieldSchema>();
    same_type(
        PhantomData::<khora_data::scene::FieldSchema>,
        PhantomData::<khora_data::scene::shape::FieldSchema>,
    );
    let _ = field_schema_fields as fn(&khora_data::scene::shape::FieldSchema);
    is_clone::<khora_data::scene::shape::FieldSchema>();
    is_copy::<khora_data::scene::shape::FieldSchema>();
    is_debug::<khora_data::scene::shape::FieldSchema>();
    is_eq::<khora_data::scene::shape::FieldSchema>();
    is_partial_eq::<khora_data::scene::shape::FieldSchema>();
    let _ = khora_data::scene::serialize_subtree;
    let _ = khora_data::scene::instantiate_subtree;
}

#[test]
fn module_ui_paths_still_resolve() {
    same_type(
        PhantomData::<khora_data::ui::components::UiFlexDirection>,
        PhantomData::<khora_core::ui::types::UiFlexDirection>,
    );
    same_type(
        PhantomData::<khora_data::ui::UiFlexDirection>,
        PhantomData::<khora_core::ui::types::UiFlexDirection>,
    );
    same_type(
        PhantomData::<khora_data::ui::components::UiRect<f32>>,
        PhantomData::<khora_core::ui::types::UiRect<f32>>,
    );
    same_type(
        PhantomData::<khora_data::ui::UiRect<f32>>,
        PhantomData::<khora_core::ui::types::UiRect<f32>>,
    );
    same_type(
        PhantomData::<khora_data::ui::components::UiVal>,
        PhantomData::<khora_core::ui::types::UiVal>,
    );
    same_type(
        PhantomData::<khora_data::ui::UiVal>,
        PhantomData::<khora_core::ui::types::UiVal>,
    );
    let _ = type_name::<khora_data::ui::components::UiNode>();
    let _ = type_name::<khora_data::ui::UiNode>();
    let _ = type_name::<khora_data::UiNode>();
    same_type(
        PhantomData::<khora_data::ui::UiNode>,
        PhantomData::<khora_data::ui::components::UiNode>,
    );
    same_type(
        PhantomData::<khora_data::UiNode>,
        PhantomData::<khora_data::ui::components::UiNode>,
    );
    let _ = ui_node_fields as fn(&khora_data::ui::components::UiNode);
    is_clone::<khora_data::ui::components::UiNode>();
    is_component::<khora_data::ui::components::UiNode>();
    is_debug::<khora_data::ui::components::UiNode>();
    is_default::<khora_data::ui::components::UiNode>();
    is_partial_eq::<khora_data::ui::components::UiNode>();
    let _ = type_name::<khora_data::ui::components::UiTransform>();
    let _ = type_name::<khora_data::ui::UiTransform>();
    let _ = type_name::<khora_data::UiTransform>();
    same_type(
        PhantomData::<khora_data::ui::UiTransform>,
        PhantomData::<khora_data::ui::components::UiTransform>,
    );
    same_type(
        PhantomData::<khora_data::UiTransform>,
        PhantomData::<khora_data::ui::components::UiTransform>,
    );
    let _ = ui_transform_fields as fn(&khora_data::ui::components::UiTransform);
    let _ = khora_data::ui::components::UiTransform::rect;
    let _ = khora_data::ui::components::UiTransform::contains;
    is_clone::<khora_data::ui::components::UiTransform>();
    is_component::<khora_data::ui::components::UiTransform>();
    is_copy::<khora_data::ui::components::UiTransform>();
    is_debug::<khora_data::ui::components::UiTransform>();
    is_default::<khora_data::ui::components::UiTransform>();
    is_partial_eq::<khora_data::ui::components::UiTransform>();
    let _ = type_name::<khora_data::ui::components::UiStyle>();
    let _ = type_name::<khora_data::ui::UiStyle>();
    let _ = type_name::<khora_data::UiStyle>();
    same_type(
        PhantomData::<khora_data::ui::UiStyle>,
        PhantomData::<khora_data::ui::components::UiStyle>,
    );
    same_type(
        PhantomData::<khora_data::UiStyle>,
        PhantomData::<khora_data::ui::components::UiStyle>,
    );
    let _ = ui_style_fields as fn(&khora_data::ui::components::UiStyle);
    is_clone::<khora_data::ui::components::UiStyle>();
    is_component::<khora_data::ui::components::UiStyle>();
    is_debug::<khora_data::ui::components::UiStyle>();
    is_default::<khora_data::ui::components::UiStyle>();
    is_partial_eq::<khora_data::ui::components::UiStyle>();
    let _ = type_name::<khora_data::ui::components::UiColor>();
    let _ = type_name::<khora_data::ui::UiColor>();
    let _ = type_name::<khora_data::UiColor>();
    same_type(
        PhantomData::<khora_data::ui::UiColor>,
        PhantomData::<khora_data::ui::components::UiColor>,
    );
    same_type(
        PhantomData::<khora_data::UiColor>,
        PhantomData::<khora_data::ui::components::UiColor>,
    );
    let _ = ui_color_fields as fn(&khora_data::ui::components::UiColor);
    let _ = khora_data::ui::components::UiColor::to_core;
    is_clone::<khora_data::ui::components::UiColor>();
    is_component::<khora_data::ui::components::UiColor>();
    is_copy::<khora_data::ui::components::UiColor>();
    is_debug::<khora_data::ui::components::UiColor>();
    is_default::<khora_data::ui::components::UiColor>();
    is_partial_eq::<khora_data::ui::components::UiColor>();
    let _ = type_name::<khora_data::ui::components::UiImage>();
    let _ = type_name::<khora_data::ui::UiImage>();
    let _ = type_name::<khora_data::UiImage>();
    same_type(
        PhantomData::<khora_data::ui::UiImage>,
        PhantomData::<khora_data::ui::components::UiImage>,
    );
    same_type(
        PhantomData::<khora_data::UiImage>,
        PhantomData::<khora_data::ui::components::UiImage>,
    );
    let _ = ui_image_fields as fn(&khora_data::ui::components::UiImage);
    let _ = khora_data::ui::components::UiImage::to_core;
    is_clone::<khora_data::ui::components::UiImage>();
    is_component::<khora_data::ui::components::UiImage>();
    is_debug::<khora_data::ui::components::UiImage>();
    is_default::<khora_data::ui::components::UiImage>();
    is_partial_eq::<khora_data::ui::components::UiImage>();
    let _ = type_name::<khora_data::ui::components::UiBorder>();
    let _ = type_name::<khora_data::ui::UiBorder>();
    let _ = type_name::<khora_data::UiBorder>();
    same_type(
        PhantomData::<khora_data::ui::UiBorder>,
        PhantomData::<khora_data::ui::components::UiBorder>,
    );
    same_type(
        PhantomData::<khora_data::UiBorder>,
        PhantomData::<khora_data::ui::components::UiBorder>,
    );
    let _ = ui_border_fields as fn(&khora_data::ui::components::UiBorder);
    let _ = khora_data::ui::components::UiBorder::to_core;
    is_clone::<khora_data::ui::components::UiBorder>();
    is_component::<khora_data::ui::components::UiBorder>();
    is_copy::<khora_data::ui::components::UiBorder>();
    is_debug::<khora_data::ui::components::UiBorder>();
    is_default::<khora_data::ui::components::UiBorder>();
    is_partial_eq::<khora_data::ui::components::UiBorder>();
    let _ = type_name::<khora_data::ui::components::UiInteractionState>();
    let _ = type_name::<khora_data::ui::UiInteractionState>();
    let _ = type_name::<khora_data::UiInteractionState>();
    same_type(
        PhantomData::<khora_data::ui::UiInteractionState>,
        PhantomData::<khora_data::ui::components::UiInteractionState>,
    );
    same_type(
        PhantomData::<khora_data::UiInteractionState>,
        PhantomData::<khora_data::ui::components::UiInteractionState>,
    );
    let _ = ui_interaction_state_variants as fn(&khora_data::ui::components::UiInteractionState);
    is_clone::<khora_data::ui::components::UiInteractionState>();
    is_copy::<khora_data::ui::components::UiInteractionState>();
    is_debug::<khora_data::ui::components::UiInteractionState>();
    is_default::<khora_data::ui::components::UiInteractionState>();
    is_eq::<khora_data::ui::components::UiInteractionState>();
    is_partial_eq::<khora_data::ui::components::UiInteractionState>();
    let _ = type_name::<khora_data::ui::components::UiInteraction>();
    let _ = type_name::<khora_data::ui::UiInteraction>();
    let _ = type_name::<khora_data::UiInteraction>();
    same_type(
        PhantomData::<khora_data::ui::UiInteraction>,
        PhantomData::<khora_data::ui::components::UiInteraction>,
    );
    same_type(
        PhantomData::<khora_data::UiInteraction>,
        PhantomData::<khora_data::ui::components::UiInteraction>,
    );
    let _ = ui_interaction_fields as fn(&khora_data::ui::components::UiInteraction);
    is_clone::<khora_data::ui::components::UiInteraction>();
    is_component::<khora_data::ui::components::UiInteraction>();
    is_debug::<khora_data::ui::components::UiInteraction>();
    is_default::<khora_data::ui::components::UiInteraction>();
    let _ = type_name::<khora_data::ui::components::UiText>();
    let _ = type_name::<khora_data::ui::UiText>();
    let _ = type_name::<khora_data::UiText>();
    same_type(
        PhantomData::<khora_data::ui::UiText>,
        PhantomData::<khora_data::ui::components::UiText>,
    );
    same_type(
        PhantomData::<khora_data::UiText>,
        PhantomData::<khora_data::ui::components::UiText>,
    );
    let _ = ui_text_fields as fn(&khora_data::ui::components::UiText);
    let _ = khora_data::ui::components::UiText::to_core;
    is_clone::<khora_data::ui::components::UiText>();
    is_component::<khora_data::ui::components::UiText>();
    is_debug::<khora_data::ui::components::UiText>();
    is_default::<khora_data::ui::components::UiText>();
    is_partial_eq::<khora_data::ui::components::UiText>();
    let _ = type_name::<khora_data::ui::image_atlas::UiImageAtlas>();
    let _ = type_name::<khora_data::ui::UiImageAtlas>();
    same_type(
        PhantomData::<khora_data::ui::UiImageAtlas>,
        PhantomData::<khora_data::ui::image_atlas::UiImageAtlas>,
    );
    let _ = khora_data::ui::image_atlas::UiImageAtlas::new;
    let _ = khora_data::ui::image_atlas::UiImageAtlas::ensure_atlas;
    let _ = khora_data::ui::image_atlas::UiImageAtlas::lock_atlas;
    let _ = khora_data::ui::image_atlas::UiImageAtlas::has_atlas;
    is_default::<khora_data::ui::image_atlas::UiImageAtlas>();
    let _ = type_name::<khora_data::ui::ExtractedUiNode>();
    let _ = extracted_ui_node_fields as fn(&khora_data::ui::ExtractedUiNode);
    is_clone::<khora_data::ui::ExtractedUiNode>();
    is_debug::<khora_data::ui::ExtractedUiNode>();
    let _ = type_name::<khora_data::ui::ExtractedUiText>();
    let _ = extracted_ui_text_fields as fn(&khora_data::ui::ExtractedUiText);
    is_clone::<khora_data::ui::ExtractedUiText>();
    is_debug::<khora_data::ui::ExtractedUiText>();
    is_partial_eq::<khora_data::ui::ExtractedUiText>();
    let _ = type_name::<khora_data::ui::UiScene>();
    let _ = ui_scene_fields as fn(&khora_data::ui::UiScene);
    let _ = khora_data::ui::UiScene::new;
    is_clone::<khora_data::ui::UiScene>();
    is_default::<khora_data::ui::UiScene>();
}

#[test]
fn crate_root_paths_still_resolve() {
    // The crate-root `pub use gpu::{..}` and `pub use ui::components::*` are
    // checked beside their items, in the `gpu` and `ui` tests; what is left
    // here are the root's re-exports of `khora_core` and the exported macro.
    same_type(
        PhantomData::<khora_data::UiFlexDirection>,
        PhantomData::<khora_core::ui::types::UiFlexDirection>,
    );
    same_type(
        PhantomData::<khora_data::UiRect<f32>>,
        PhantomData::<khora_core::ui::types::UiRect<f32>>,
    );
    same_type(
        PhantomData::<khora_data::UiVal>,
        PhantomData::<khora_core::ui::types::UiVal>,
    );
    // `register_flow!` is `#[macro_export]`ed at the crate root; the probe flow
    // below is registered through it, and its registration must be collected.
    assert!(
        inventory::iter::<khora_data::flow::FlowRegistration>
            .into_iter()
            .any(|r| r.name == <ProbeFlow as khora_data::flow::Flow>::NAME),
        "register_flow! no longer registers through khora_data::flow::FlowRegistration"
    );
}

// ---------------------------------------------------------------------------
// Paths other crates of the workspace use today (`crates/`, `examples/`,
// `xtask/`, brace imports included; the editor's and the
// sandbox's `khora_sdk::khora_data::...` spellings reach the same items through
// the SDK's `pub use khora_data;`). The trailing comment names the users.
// ---------------------------------------------------------------------------

fn is_component_via_ecs<T: khora_data::ecs::Component>() {}

#[test]
fn paths_used_by_other_crates_still_resolve() {
    let _ = khora_data::AssetEviction::new; // khora-sdk
    let _ = type_name::<khora_data::AssetStore>(); // khora-agents, khora-io, sandbox
    let _ = khora_data::AssetStore::new; // khora-sdk
    let _ = type_name::<khora_data::EnvironmentMap>(); // khora-sdk
    let _ = type_name::<khora_data::IblBaker>(); // khora-agents
    let _ = khora_data::IblBaker::new; // khora-sdk
    let _ = type_name::<khora_data::assets::Assets<khora_data::assets::SoundData>>(); // khora-agents, khora-io, khora-lanes
    let _ = type_name::<khora_data::assets::SoundData>(); // khora-io, khora-lanes, khora-sdk
    let _ = type_name::<khora_data::ecs::AudioSource>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::BodyMotion>(); // khora-agents
    let _ = type_name::<khora_data::ecs::Camera>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::ecs::Children>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::Collider>(); // khora-sdk
    let _ = khora_data::ecs::Collider::new_box; // khora-agents
    let _ = khora_data::ecs::Collider::new_sphere; // khora-agents
    is_component_via_ecs::<khora_data::ecs::Transform>(); // khora-agents, khora-sdk
    component_bundle_trait_items::<khora_data::ecs::Transform>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::DataSystemRegistration>(); // khora-control, khora-io
    let _ = type_name::<khora_data::ecs::EcsMaintenance>(); // khora-agents
    let _ = khora_data::ecs::EcsMaintenance::new; // khora-sdk
    let _ = type_name::<khora_data::ecs::GlobalTransform>(); // khora-agents, khora-io, khora-sdk
    let _ = khora_data::ecs::GlobalTransform::at_position; // khora-agents
    let _ = khora_data::ecs::GlobalTransform::default; // khora-agents
    let _ = type_name::<khora_data::ecs::KinematicCharacterController>(); // khora-agents
    let _ = type_name::<khora_data::ecs::Light>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::ecs::AssetRef<Box<dyn Material>>>(); // khora-io, khora-sdk
    let _ = type_name::<khora_data::scene::MaterialRegistration>(); // khora-io
    let _ = type_name::<khora_data::ecs::AssetRef<Mesh>>(); // khora-io, khora-sdk
    let _ = type_name::<khora_data::ecs::Name>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::Parent>(); // khora-agents, khora-io, khora-sdk
    let _ = type_name::<khora_data::ecs::PlaybackState>(); // khora-lanes
    let _ = type_name::<khora_data::ecs::ProjectionType>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::Query<'static, &'static khora_data::ecs::Transform>>(); // khora-sdk
    let _ =
        type_name::<khora_data::ecs::QueryMut<'static, &'static mut khora_data::ecs::Transform>>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::RigidBody>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::ecs::SemanticDomain>(); // khora-agents, khora-editor
    let _ = type_name::<khora_data::ecs::SimulatedTransform>(); // khora-agents
    let _ = type_name::<khora_data::ecs::Tag>(); // khora-editor, khora-sdk
    let _ = type_name::<khora_data::ecs::Teleported>(); // khora-agents, khora-editor
    let _ = type_name::<khora_data::ecs::TickPhase>(); // khora-agents, khora-control, khora-io, khora-sdk
    let _ = khora_data::ecs::TickPhase::Maintenance; // khora-agents
    let _ = khora_data::ecs::TickPhase::PostSimulation; // khora-agents
    let _ = khora_data::ecs::TickPhase::PreExtract; // khora-agents
    let _ = khora_data::ecs::TickPhase::PreSimulation; // khora-agents
    let _ = type_name::<khora_data::ecs::Transform>(); // khora-agents, khora-io, khora-sdk
    let _ = type_name::<khora_data::ecs::Without<khora_data::ecs::Transform>>(); // khora-io, khora-sdk
    let _ = type_name::<khora_data::ecs::World>(); // khora-agents, khora-control, khora-io, khora-sdk
    world_query_trait_items::<&'static khora_data::ecs::Transform>(); // khora-sdk
    let _ = type_name::<khora_data::ecs::layout::LayoutAdvisor>(); // khora-control
    let _ = type_name::<khora_data::ecs::layout::LayoutRecommendation>(); // khora-control
    let _ = khora_data::scene::material_to_json; // khora-editor, khora-io
    let _ = khora_data::ecs::systems::collision_to_script::TOUCHED; // khora-agents
    let _ = type_name::<khora_data::flow::AudioPlaybackUpdate>(); // khora-lanes
    let _ = type_name::<khora_data::flow::AudioPlaybackWriteback>(); // khora-lanes
    let _ = type_name::<khora_data::flow::AudioSourceSnapshot>(); // khora-lanes
    let _ = type_name::<khora_data::flow::AudioView>(); // khora-agents, khora-lanes
    flow_trait_items::<khora_data::flow::ScriptFlow>(); // khora-agents
    let _ = type_name::<khora_data::flow::FlowRegistration>(); // khora-control
    let _ = type_name::<khora_data::flow::PhysicsStepResult>(); // khora-lanes
    let _ = type_name::<khora_data::flow::ScriptFlow>(); // khora-agents
    let _ = type_name::<khora_data::flow::ScriptInstance>(); // khora-agents, khora-lanes
    let _ = type_name::<khora_data::flow::ScriptProgram>(); // khora-agents, khora-lanes
    let _ = type_name::<khora_data::flow::ScriptView>(); // khora-agents, khora-lanes
    let _ = khora_data::flow::Selection::new; // khora-agents
    let _ = type_name::<khora_data::flow::ShadowMatrices>(); // khora-agents, khora-lanes
    let _ = type_name::<khora_data::flow::ShadowView>(); // khora-agents, khora-lanes
    let _ = type_name::<khora_data::render::EditorViewportOverride>(); // khora-editor
    let _ = khora_data::render::EditorViewportOverride::new; // khora-editor
    let _ = type_name::<khora_data::render::ExtractedLight>(); // khora-lanes
    let _ = type_name::<khora_data::render::ExtractedMesh>(); // khora-lanes
    let _ = type_name::<khora_data::render::ExtractedView>(); // khora-editor, khora-lanes
    let _ = type_name::<khora_data::render::FrameGraph>(); // khora-sdk
    let _ = type_name::<khora_data::render::GizmoFrame>(); // khora-lanes
    let _ = khora_data::render::GizmoFrame::default; // khora-sdk
    let _ = type_name::<khora_data::render::GridConfig>(); // khora-lanes
    let _ = khora_data::render::GridConfig::default; // khora-sdk
    let _ = type_name::<khora_data::render::GizmoPassSlot>(); // khora-lanes, khora-sdk
    let _ = type_name::<khora_data::render::GridPassSlot>(); // khora-lanes, khora-sdk
    let _ = type_name::<khora_data::render::WireframePassSlot>(); // khora-lanes, khora-sdk
    let _ = type_name::<khora_data::render::PassContribution>(); // khora-agents
    let _ = type_name::<khora_data::render::PassDescriptor>(); // khora-agents
    let _ = type_name::<khora_data::render::RenderWorld>(); // khora-agents, khora-lanes
    let _ = type_name::<khora_data::render::ResourceId>(); // khora-agents
    let _ = type_name::<khora_data::render::ScenePassSlot>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::render::SharedFrameGraph>(); // khora-sdk
    let _ = type_name::<khora_data::render::GizmoView>(); // khora-agents, khora-editor (as khora_sdk::khora_data::…), khora-lanes, khora-sdk
    let _ = type_name::<khora_data::render::GridView>(); // khora-agents, khora-editor (as khora_sdk::khora_data::…), khora-lanes, khora-sdk
    let _ = type_name::<khora_data::render::WireframeView>(); // khora-agents, khora-editor (as khora_sdk::khora_data::…), khora-lanes, khora-sdk
    let _ = type_name::<khora_data::render::SkyboxPassSlot>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::render::TransparentPassSlot>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::render::UiPassSlot>(); // khora-agents, khora-sdk
    let _ = type_name::<khora_data::render::WireframeConfig>(); // khora-lanes
    let _ = khora_data::render::WireframeConfig::default; // khora-sdk
    let _ = khora_data::render::extract_active_camera_view; // khora-agents, khora-editor
    let _: f32 = khora_data::render::FALLBACK_ASPECT; // khora-agents
    let _ = khora_data::render::submit_frame_graph; // khora-io
    let _ = type_name::<khora_data::scene::ComponentRegistration>(); // khora-io, khora-sdk
    let _ = type_name::<khora_data::scene::ComponentShape>(); // khora-io
    let _ = khora_data::scene::instantiate_subtree; // khora-io
    let _ = khora_data::scene::provenance_of; // khora-editor
    let _ = khora_data::scene::serialize_subtree; // khora-sdk
    let _ = type_name::<khora_data::ui::UiImageAtlas>(); // khora-agents
    let _ = khora_data::ui::UiImageAtlas::new; // khora-sdk
    let _ = type_name::<khora_data::ui::UiScene>(); // khora-agents, khora-lanes

    // Named by doc links and by `docs/src`.
    let _ = type_name::<khora_data::ecs::ComponentProvenance>(); // khora-editor (doc link)
    let _ = type_name::<khora_data::ecs::AudioListener>(); // docs/src
    let _ = type_name::<khora_data::ui::UiText>(); // docs/src
    let _ = khora_data::flow::combine_cache_key::<[u64; 2]>; // docs/src
}

// ---------------------------------------------------------------------------
// `#[derive(Component)]` emits a `#[doc(hidden)]` `pub struct SerializableX`
// mirror next to each component, with `From` both ways. Rustdoc does not list
// them, but they are public paths through the same glob re-exports.
// ---------------------------------------------------------------------------

fn is_from<A: From<B>, B: From<A>>() {}

#[test]
fn derive_generated_mirrors_still_resolve() {
    let _ = type_name::<khora_data::ecs::SerializableAudioListener>();
    is_from::<khora_data::ecs::AudioListener, khora_data::ecs::SerializableAudioListener>();
    let _ = type_name::<khora_data::ecs::SerializableAudioSource>();
    is_from::<khora_data::ecs::AudioSource, khora_data::ecs::SerializableAudioSource>();
    let _ = type_name::<khora_data::ecs::SerializableCamera>();
    is_from::<khora_data::ecs::Camera, khora_data::ecs::SerializableCamera>();
    let _ = type_name::<khora_data::ecs::SerializableChildren>();
    is_from::<khora_data::ecs::Children, khora_data::ecs::SerializableChildren>();
    let _ = type_name::<khora_data::ecs::SerializableGlobalTransform>();
    is_from::<khora_data::ecs::GlobalTransform, khora_data::ecs::SerializableGlobalTransform>();
    let _ = type_name::<khora_data::ecs::SerializableLight>();
    is_from::<khora_data::ecs::Light, khora_data::ecs::SerializableLight>();
    let _ = type_name::<khora_data::ecs::SerializableName>();
    is_from::<khora_data::ecs::Name, khora_data::ecs::SerializableName>();
    let _ = type_name::<khora_data::ecs::SerializableParent>();
    is_from::<khora_data::ecs::Parent, khora_data::ecs::SerializableParent>();
    let _ = type_name::<khora_data::ecs::SerializableActiveEvents>();
    is_from::<khora_data::ecs::ActiveEvents, khora_data::ecs::SerializableActiveEvents>();
    let _ = type_name::<khora_data::ecs::SerializableBodyMotion>();
    is_from::<khora_data::ecs::BodyMotion, khora_data::ecs::SerializableBodyMotion>();
    let _ = type_name::<khora_data::ecs::SerializableCollider>();
    is_from::<khora_data::ecs::Collider, khora_data::ecs::SerializableCollider>();
    let _ = type_name::<khora_data::ecs::SerializableKinematicCharacterController>();
    is_from::<
        khora_data::ecs::KinematicCharacterController,
        khora_data::ecs::SerializableKinematicCharacterController,
    >();
    let _ = type_name::<khora_data::ecs::SerializablePhysicsDebugData>();
    is_from::<khora_data::ecs::PhysicsDebugData, khora_data::ecs::SerializablePhysicsDebugData>();
    let _ = type_name::<khora_data::ecs::SerializableRigidBody>();
    is_from::<khora_data::ecs::RigidBody, khora_data::ecs::SerializableRigidBody>();
    let _ = type_name::<khora_data::ecs::SerializableSimulatedTransform>();
    is_from::<khora_data::ecs::SimulatedTransform, khora_data::ecs::SerializableSimulatedTransform>(
    );
    let _ = type_name::<khora_data::ecs::SerializableTag>();
    is_from::<khora_data::ecs::Tag, khora_data::ecs::SerializableTag>();
    let _ = type_name::<khora_data::ecs::SerializableTeleported>();
    is_from::<khora_data::ecs::Teleported, khora_data::ecs::SerializableTeleported>();
    let _ = type_name::<khora_data::ecs::SerializableTraveller>();
    is_from::<khora_data::ecs::Traveller, khora_data::ecs::SerializableTraveller>();
    let _ = type_name::<khora_data::ecs::SerializableTransform>();
    is_from::<khora_data::ecs::Transform, khora_data::ecs::SerializableTransform>();
    let _ = type_name::<khora_data::ui::components::SerializableUiNode>();
    let _ = type_name::<khora_data::ui::SerializableUiNode>();
    let _ = type_name::<khora_data::SerializableUiNode>();
    is_from::<khora_data::ui::components::UiNode, khora_data::ui::components::SerializableUiNode>();
    let _ = type_name::<khora_data::ui::components::SerializableUiTransform>();
    let _ = type_name::<khora_data::ui::SerializableUiTransform>();
    let _ = type_name::<khora_data::SerializableUiTransform>();
    is_from::<
        khora_data::ui::components::UiTransform,
        khora_data::ui::components::SerializableUiTransform,
    >();
    let _ = type_name::<khora_data::ui::components::SerializableUiStyle>();
    let _ = type_name::<khora_data::ui::SerializableUiStyle>();
    let _ = type_name::<khora_data::SerializableUiStyle>();
    is_from::<khora_data::ui::components::UiStyle, khora_data::ui::components::SerializableUiStyle>(
    );
    let _ = type_name::<khora_data::ui::components::SerializableUiColor>();
    let _ = type_name::<khora_data::ui::SerializableUiColor>();
    let _ = type_name::<khora_data::SerializableUiColor>();
    is_from::<khora_data::ui::components::UiColor, khora_data::ui::components::SerializableUiColor>(
    );
    let _ = type_name::<khora_data::ui::components::SerializableUiImage>();
    let _ = type_name::<khora_data::ui::SerializableUiImage>();
    let _ = type_name::<khora_data::SerializableUiImage>();
    is_from::<khora_data::ui::components::UiImage, khora_data::ui::components::SerializableUiImage>(
    );
    let _ = type_name::<khora_data::ui::components::SerializableUiBorder>();
    let _ = type_name::<khora_data::ui::SerializableUiBorder>();
    let _ = type_name::<khora_data::SerializableUiBorder>();
    is_from::<khora_data::ui::components::UiBorder, khora_data::ui::components::SerializableUiBorder>(
    );
    let _ = type_name::<khora_data::ui::components::SerializableUiInteraction>();
    let _ = type_name::<khora_data::ui::SerializableUiInteraction>();
    let _ = type_name::<khora_data::SerializableUiInteraction>();
    is_from::<
        khora_data::ui::components::UiInteraction,
        khora_data::ui::components::SerializableUiInteraction,
    >();
    let _ = type_name::<khora_data::ui::components::SerializableUiText>();
    let _ = type_name::<khora_data::ui::SerializableUiText>();
    let _ = type_name::<khora_data::SerializableUiText>();
    is_from::<khora_data::ui::components::UiText, khora_data::ui::components::SerializableUiText>();
}

/// The roles of the data layer's registrations, and what a Flow is handed.
#[test]
fn role_and_flow_context_paths_are_public() {
    type Roles = Vec<(&'static str, khora_data::ecs::Role)>;
    type Families = std::collections::BTreeSet<khora_core::agent::gorna::AgentId>;
    type Checked = Result<(), khora_data::ecs::ServesUnknownFamily>;

    let _ = type_name::<khora_data::ecs::Role>();
    let _ = khora_data::ecs::Role::Upkeep;
    let _ = khora_data::ecs::Role::Serves;
    let _ = type_name::<khora_data::ecs::ServesUnknownFamily>();
    let _: fn(Roles, &Families) -> Checked = khora_data::ecs::check_roles;
    let _ = khora_data::ecs::registered_roles;
    let _ = type_name::<khora_data::flow::FlowContext>();
    let _ = khora_data::flow::FlowContext {
        resumed: true,
        scope: None,
    };
}

/// A component read from a save, not yet in any world, is a
/// `StagedComponent` — what a registration's `stage` gives — at
/// `khora_data::scene` and its `component_registration` module; the name
/// `Staged` stays with the lane's reserve trait (`khora_core::lane::Staged`),
/// and `Prepared` with a prepared scene load.
#[test]
fn a_staged_component_has_a_name_of_its_own() {
    use khora_data::scene::StagedComponent;
    type Stage = fn(
        &khora_data::scene::record::Record,
        &mut dyn khora_data::scene::record::ReferenceReader,
    ) -> Result<StagedComponent, khora_data::scene::record::RecordError>;
    fn staged_component_fields(x: &StagedComponent) {
        let _ = &x.component;
        let _: &Vec<khora_data::scene::record::ReportEntry> = &x.report;
    }
    fn stage_of(x: &khora_data::scene::ComponentRegistration) -> Stage {
        x.stage
    }

    let _ = type_name::<StagedComponent>();
    let _ = staged_component_fields as fn(&StagedComponent);
    same_type(
        PhantomData::<khora_data::scene::StagedComponent>,
        PhantomData::<khora_data::scene::component_registration::StagedComponent>,
    );
    let _ = stage_of as fn(&khora_data::scene::ComponentRegistration) -> Stage;

    let _ = type_name::<khora_data::scene::Prepared>();
}

fn sheet_fields(x: &khora_data::scene::Sheet) {
    let khora_data::scene::Sheet {
        traits,
        drawn,
        added,
        removed,
        erased,
        orders,
        witnesses,
        declared,
        redeclared,
    } = x;
    let _: &Vec<khora_data::scene::Redeclared> = redeclared;
    let _: &Vec<khora_data::scene::DeclaredRecord> = declared;
    let _: (&Vec<khora_data::scene::TraitColumn>, _, _) = (traits, erased, removed);
    let _: [&khora_data::scene::SceneRecord; 3] = [drawn, added, witnesses];
    let _: &Vec<khora_data::scene::ChildOrder> = orders;
}

fn redeclared_fields(x: &khora_data::scene::Redeclared) {
    let khora_data::scene::Redeclared { component, below } = x;
    let _: (&String, &khora_data::scene::Digest) = (component, below);
}

fn trait_column_fields(x: &khora_data::scene::TraitColumn) {
    let _: (&String, &khora_data::scene::LeafPath) = (&x.component, &x.path);
    let _: &Vec<khora_data::scene::Digest> = &x.below;
    let _: [&Vec<khora_data::scene::record::Record>; 2] = [&x.values, &x.was];
    let _: &Vec<khora_core::ecs::PersistentId> = &x.rows;
}

fn leaf_step_variants(x: &khora_data::scene::LeafStep) {
    match x {
        khora_data::scene::LeafStep::Field(..) => {}
        khora_data::scene::LeafStep::Variant(..) => {}
    }
}

fn child_order_fields(x: &khora_data::scene::ChildOrder) {
    let _: (&Option<khora_core::ecs::PersistentId>, _) = (&x.parent, &x.placed);
    for khora_data::scene::Placed {
        child,
        after,
        before,
    } in &x.placed
    {
        let _: (&khora_core::ecs::PersistentId, _) = (child, after);
        let _: &Option<khora_core::ecs::PersistentId> = before;
    }
}

fn field_merge_fields(x: &khora_data::scene::FieldMerge) {
    let _: (&&'static str, &khora_core::merge::MergeRule) = (&x.field, &x.rule);
    let _ = (&x.tolerance, &x.whole, &x.range);
}

/// The sheet and its parts, at `khora_data::scene` and its `sheet` module.
#[test]
fn sheet_paths_are_public() {
    let _ = sheet_fields as fn(&khora_data::scene::Sheet);
    let _ = trait_column_fields as fn(&khora_data::scene::TraitColumn);
    let _ = leaf_step_variants as fn(&khora_data::scene::LeafStep);
    let _ = redeclared_fields as fn(&khora_data::scene::Redeclared);
    let _ = child_order_fields as fn(&khora_data::scene::ChildOrder);
    let _ = field_merge_fields as fn(&khora_data::scene::FieldMerge);
    same_type(
        PhantomData::<khora_data::scene::Sheet>,
        PhantomData::<khora_data::scene::sheet::Sheet>,
    );
    let _ = khora_data::scene::Sheet::between;
    let _ = khora_data::scene::Sheet::over;
    let _ = khora_data::scene::Sheet::is_empty;
    let _ = khora_data::scene::Digest::of;
    let _ = khora_data::scene::steps_to_leaf;
    is_default::<khora_data::scene::Sheet>();
    is_clone::<khora_data::scene::Sheet>();
    is_debug::<khora_data::scene::Sheet>();
    is_partial_eq::<khora_data::scene::Sheet>();
    is_copy::<khora_data::scene::Digest>();
    is_eq::<khora_data::scene::Digest>();
    is_hash::<khora_data::scene::Digest>();
    is_display::<khora_data::scene::LeafPath>();
    is_eq::<khora_data::scene::LeafPath>();
    is_copy::<khora_data::scene::FieldMerge>();
}
