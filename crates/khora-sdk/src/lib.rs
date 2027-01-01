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

//! The Khora Engine's Software Development Kit: the one crate a game depends on.
//!
//! The internal crates (`khora-agents`, `khora-control`, …) are implementation
//! details; what a game needs is re-exported here. See the book:
//! reference/sdk.md, "SDK re-exports".
//!
//! # Examples
//!
//! A minimal game is an [`EngineApp`] handed to [`run_winit`]. The SDK owns the
//! engine loop; your type owns the game logic. Everything you need for game code
//! is in [`prelude`].
//!
//! ```rust,no_run
//! use khora_sdk::prelude::*;
//! use khora_sdk::prelude::math::Vec3;
//! use khora_sdk::{
//!     run_winit, EngineApp, GameWorld, PhaseProvider, Runtime, Vessel, WindowConfig,
//! };
//! use khora_sdk::winit_adapters::WinitWindowProvider;
//!
//! struct MyGame;
//!
//! impl EngineApp for MyGame {
//!     fn window_config() -> WindowConfig {
//!         WindowConfig { title: "My Game".into(), ..WindowConfig::default() }
//!     }
//!     fn new() -> Self {
//!         MyGame
//!     }
//!     fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
//!         // Spawn a camera looking down the -Z axis.
//!         let camera = ecs::Camera::new_perspective(
//!             std::f32::consts::FRAC_PI_4,
//!             0.1,
//!             1000.0,
//!         );
//!         Vessel::at(world, Vec3::new(0.0, 2.0, 10.0))
//!             .with_component(camera)
//!             .build();
//!     }
//!     fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
//! }
//!
//! // `PhaseProvider` is a required super-trait; its default (no custom
//! // phases) is enough for most games.
//! impl PhaseProvider for MyGame {}
//!
//! fn main() -> anyhow::Result<()> {
//!     run_winit::<WinitWindowProvider, MyGame>(|_window, _runtime, _event_loop| {
//!         // Wire backends (renderer, physics, audio, …) into `_runtime` here.
//!     })
//! }
//! ```

#![warn(missing_docs)]

mod engine;
mod game_assets;
mod game_seal;
mod game_world;
mod run_default;
mod runtime_config;
pub mod saves_tried;
pub mod scripts;
pub mod stamps;
mod traits;
mod unregistered_asset;
mod unregistered_reason;
mod vessel;
mod window_provider;
pub mod winit_adapters;
mod winit_window_provider;

pub use engine::{EngineBootstrap, EngineCore};
pub use engine::{Readiness, ReadinessHold, ReadinessProgress, ReadinessState, ReadinessTicket};
pub use game_assets::open_game_assets;
pub use game_world::{DeclaredComponentError, GameWorld};
pub use run_default::run_default;
pub use runtime_config::{
    RuntimeConfig, DEFAULT_GAME_VERSION, DEFAULT_SCENE_REL_PATH, RUNTIME_CONFIG_FILE,
};
pub use traits::{EngineApp, PhaseProvider, WindowProvider};
pub use unregistered_asset::UnregisteredAsset;
pub use unregistered_reason::UnregisteredReason;

/// The engine's version, as the SDK was built: what an application that does
/// not name its game's version is versioned by.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

// The game an application is (`EngineApp::game_identity`).
pub use khora_core::app::GameIdentity;
pub use vessel::{spawn_cube_at, spawn_plane, spawn_sphere, Vessel};
pub use winit_adapters::{run_winit, WinitAppRunner};

pub use winit_adapters::WinitWindowProvider;

// ─────────────────────────────────────────────────────────────────────
// Editor UI re-exports — so editor panels can import from SDK only
// ─────────────────────────────────────────────────────────────────────
pub mod editor_ui;

pub mod tool_ui;

// ─────────────────────────────────────────────────────────────────────
// Re-exports from internal crates — the SDK is the single entry point
// ─────────────────────────────────────────────────────────────────────

// Control / DCC
pub use khora_control::{DccConfig, DccService, FrameTarget};
// Which families run: the application switches them, the frame boundary
// settles the switch.
pub use khora_core::agent::Activation;
// The agent registry is a read-only surface for the editor's Control Plane
// panel; the scheduler and the budget channel stay internal. `DccContext` is
// the DCC's situational context, for the editor.
pub use khora_control::agent_registry::AgentRegistry;
pub use khora_control::DccContext;

// Core types
pub use khora_core::agent::gorna::{AgentHints, AgentId, EngineHint, StrategyId};
pub use khora_core::agent::{AgentImportance, ExecutionPhase, ExecutionTiming};
pub use khora_core::telemetry::monitoring::HostMonitors;
pub use khora_core::telemetry::{MonitoredResourceType, TelemetryEvent};
pub use khora_core::ui::editor::gizmo::GizmoLineInstance;
pub use khora_core::ui::editor::viewport_texture::ViewportTextureHandle;
pub use khora_core::ui::editor::{
    AssetEntry, ComponentJson, EditorMode, EditorPanel, EditorShell, EditorState, EntityIcon,
    FontFamilyHint, GizmoMode, Icon, InspectedEntity, Interaction, LogEntry, LogLevel,
    PanelLocation, PlayMode, PropertyEdit, SceneNode, StatusBarData, TextAlign, UiBuilder,
};
pub use khora_core::ui::fonts::{FontHandle, FontPack, NamedFont};
pub use khora_core::ui::theme::UiTheme;
pub use khora_core::{Backends, Resources, Runtime, Services};

// Telemetry service
pub use khora_telemetry::MonitorRegistry;
pub use khora_telemetry::TelemetryService;

// Infra / monitors
pub use khora_infra::telemetry::memory_monitor::MemoryMonitor;

// I/O
pub use khora_core::asset::{AssetSource, IndexKind, IndexTicket};
/// The levels a game opens as zones, and the zones it opened.
pub use khora_core::ecs::ZoneId;
pub use khora_core::scene::{SceneFile, SerializationGoal};
/// How long an asset nothing names sleeps before it is freed: an app provides its own in `EngineApp::provide`.
pub use khora_data::assets::LivenessConfig;
pub use khora_data::assets::SoundData;
/// What a game keeps outside its world, saved with it.
pub use khora_data::register_save_section;
pub use khora_data::scene::record::LoadReport;
pub use khora_data::scene::saving::{GameLevel, GameSave, SaveTicket};
pub use khora_data::scene::{SaveSection, SectionUnread};
pub use khora_io::asset::decoders::audio::SymphoniaDecoder;
/// The key stamped into a runtime binary, which its packs are verified with.
pub use khora_io::asset::pack_key::{slot_magic, stamp_pack_key, stamped_pack_key};
/// Signed packs: the key a build signs with, and what a runtime verifies.
pub use khora_io::asset::signing::{PackKey, PackSealError, PackSigner, SignedManifest};
/// The file extensions of the asset kinds: the kind of a file, the extension a new file of a kind takes.
pub use khora_io::asset::{extension_for_kind, kind_of_path};
pub use khora_io::asset::{install_indexing, IndexHub, IndexOutcome};
pub use khora_io::asset::{
    AssetChangeEvent, AssetChangeKind, AssetDecoder, AssetIdRegistry, AssetIo, AssetReader,
    AssetService, AssetWatch, AssetWatcher, AssetWriter, DecoderRegistration, FileLoader,
    FileSystemResolver, IndexBuilder, LeftOutFile, LeftOutReason, MeshDispatcher, PackBuilder,
    PackHeader, PackLoader, PackOutput, PackProgress, PACK_FORMAT_VERSION, PACK_HEADER_SIZE,
    PACK_MAGIC,
};
pub use khora_io::checkpoints::{
    install_checkpoints, CheckpointConfig, CheckpointHub, CheckpointRefused,
};
/// The file-system helpers the tools share: resolving paths, atomic writes,
/// bounded reads, walking a tree.
pub use khora_io::fs;
pub use khora_io::game_saves::{
    install_game_saving, read_save, write_save, GameSaveHub, GameSaveOutcome, SaveEnd,
    SaveUnreadable,
};
pub use khora_io::levels::{AssetLevels, LevelSource, NoLevels};
pub use khora_io::scene_loads::{install_scene_loading, LoadOutcome, SceneLoadHub};
pub use khora_io::serialization::{
    read_stamp, stamp_catalog, ReaderStamps, SerializationService, SerializationServiceError,
};
/// The logical name of a shader file under a project's assets — what an
/// overlay of it replaces.
pub use khora_io::systems::shader_hot_reload::logical_name_for_shader_path;
/// The trust boundary: how much a file is trusted, what was refused, and
/// what the user decided of each project.
pub use khora_io::trust;
/// The user's folders the engine keeps its files in: `~/.khora`, a game's
/// data folder.
pub use khora_io::user_dirs;
pub use khora_io::zones::{ZoneHub, ZoneRefused, ZoneStage, ZoneState};
pub use khora_telemetry::MetricsRegistry;

// Mesh type (used by editor ops)
pub use khora_core::renderer::api::gpu_scene::mesh::Mesh;

// Scene environment — selects the equirectangular map the IBL bake projects
// onto the environment cube (absent ⇒ the procedural sky is baked instead).
pub use khora_data::EnvironmentMap;

/// Renderer API modules: the GPU scene, GPU resources and lights.
pub mod renderer;

// The renderers: into a window, and into textures of their own.
pub use khora_infra::{OffscreenAdapter, OffscreenRenderSystem, WgpuRenderSystem};

// Backend implementations and their traits — apps insert these into
// `Runtime::backends` / `Runtime::resources` during the `run_winit`
// bootstrap closure to wire the engine to its physics, layout, text and
// audio backends.
pub use khora_core::audio::{AudioDevice, AudioMixBus, AudioStream, StreamInfo};
pub use khora_core::physics::PhysicsProvider;
pub use khora_core::renderer::traits::PipelineSystem;
pub use khora_core::ui::LayoutSystem;
pub use khora_infra::audio::cpal::CpalAudioDevice;
pub use khora_infra::graphics::WgpuPipelineSystem;
pub use khora_infra::graphics::EGUI_WGSL;
pub use khora_infra::physics::rapier::RapierPhysicsWorld;
pub use khora_infra::ui::TaffyLayoutSystem;
pub use khora_infra::DefaultMixBus;

// Data / ECS (needed for world restore)
pub use khora_data;

// Re-export types used by editor panels and gizmo code
pub use khora_core;
pub use khora_core::math::Mat4;
pub use khora_core::renderer::traits::RenderSystem;

// Scene I/O
pub use khora_data::scene::ComponentRegistration;
pub use khora_data::scene::{instantiate_subtree, serialize_subtree};

// Lanes — re-exported so the editor can reach built-in shaders without
// taking a direct dependency on khora-lanes.
pub use khora_lanes;

// Winit — re-exported so the editor can downcast the opaque `&dyn Any`
// `event_loop` argument passed to the `run_winit` bootstrap closure.
pub use winit;

// Re-export inventory for editor
pub extern crate inventory;

pub mod prelude;

// Re-export InputEvent at crate level for trait usage
pub use khora_core::platform::{InputEvent, KeyCode, MouseButton};

pub use engine::PRIMARY_VIEWPORT;

/// Raw window icon data for native window creation.
#[derive(Clone, Debug)]
pub struct WindowIcon {
    /// RGBA8 pixel buffer stored row-major.
    pub rgba: Vec<u8>,
    /// Icon width in pixels.
    pub width: u32,
    /// Icon height in pixels.
    pub height: u32,
}

/// Window configuration for applications.
#[derive(Clone, Debug)]
pub struct WindowConfig {
    /// Window title shown by the platform window manager.
    pub title: String,
    /// Initial window width in pixels.
    pub width: u32,
    /// Initial window height in pixels.
    pub height: u32,
    /// Optional custom window icon.
    pub icon: Option<WindowIcon>,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Khora Engine".to_owned(),
            width: 1024,
            height: 768,
            icon: None,
        }
    }
}
