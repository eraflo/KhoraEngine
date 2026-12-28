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

//! The default runtime: what it reads beside its binary, and how it starts.
//!
//! The tests drive the runtime app through `EngineCore::bootstrap` and `tick`,
//! without a window. Work filed off the frame spans frames, so they wait a
//! bounded number of frames for it, never assuming the frame that lands it.

use super::*;
use crate::game_assets::build_asset_service;
use crate::game_seal::GameSeal;
use crate::khora_core::asset::{AssetUUID, IndexTicket};
use crate::khora_core::ecs::entity::EntityId;
use crate::khora_core::renderer::api::gpu_scene::Mesh;
use crate::khora_core::scene::LoadTicket;
use crate::khora_core::script::ScriptValue;
use crate::prelude::ecs::{Name, Transform};
use crate::prelude::math::Vec3;
use crate::scripts::{CompileHub, CompileTicket};
use crate::{AssetService, MetricsRegistry};
use crate::{
    EngineCore, IndexHub, Readiness, ReadinessProgress, ReadinessState, SceneLoadHub,
    SerializationGoal, SerializationService,
};
use anyhow::anyhow;
use khora_io::asset::signing::{PackKey, PackSealError, PackSigner};
use khora_io::asset::PackManifest;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The `runtime.json` the editor's Build Game writes for "Khora Demo", Release preset.
///
/// The editor's own test compares what it writes against the same file, so
/// the writer and this reader are held to one schema.
const WRITTEN_BY_THE_EDITOR: &str = include_str!("../../tests/fixtures/runtime.json");

/// One file per asset kind the index builder knows.
///
/// The bytes are not a valid asset of any kind: the probe only asks whether a
/// decoder is registered for the kind, not whether it accepts the file.
const PROBES: &[&str] = &[
    "probe.obj",
    "probe.png",
    "probe.wav",
    "probe.wgsl",
    "probe.ttf",
    "probe.kscene",
    "probe.kmat",
    "probe.erg",
    "probe.kstamp",
];

/// The asset kinds a loose-files project can decode. The editor's
/// `ProjectVfs` test pins the same list.
const DECODABLE: &[&str] = &[
    "font", "material", "mesh", "script", "shader", "sound", "stamp", "texture",
];

/// The most frames a piece of work filed off the frame may take to land.
///
/// It spans the background run, the frame start that hands it over and the
/// boundary that takes it in. Frames are ~10 ms apart here, so this is seconds.
const MAX_FRAMES: usize = 500;

/// How many tickets of each hub are looked at to tell whether anything is in flight.
///
/// A hub numbers its tickets from 1, and a runtime files a handful at start-up.
const TICKETS: u64 = 16;

/// One triangle, as an `.obj`.
const TRIANGLE: &[u8] = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

/// The scene the runtime opens when `runtime.json` names none.
pub(crate) const DEFAULT_SCENE: &str = "scenes/default.kscene";

/// A behaviour counting the frames it ran in `older`.
pub(crate) const COUNTER: &str = "behavior Counter {
    int older = 0;
    void Update(float dt) { older += 1; }
}";

/// The entity of the default scene running [`COUNTER`].
const WATCHMAN: &str = "Watchman";

fn fixture_field(name: &str) -> serde_json::Value {
    let value: serde_json::Value =
        serde_json::from_str(WRITTEN_BY_THE_EDITOR).expect("the fixture is valid JSON");
    value[name].clone()
}

/// A fresh scratch directory for one test, unique across the tests of this
/// process.
fn scratch_dir(tag: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("khora-sdk-{tag}-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The asset kinds among [`PROBES`] that `svc` has a decoder for, sorted.
fn decodable_types(svc: &mut AssetService) -> Result<Vec<String>> {
    let mut decodable = Vec::new();
    for file in PROBES {
        let uuid = AssetUUID::new_v5(file);
        let type_name = svc
            .index()
            .get_metadata(&uuid)
            .ok_or_else(|| anyhow!("{file} is not indexed"))?
            .kind
            .to_string();
        let no_decoder = match svc.load::<Mesh>(&uuid) {
            Ok(_) => false,
            Err(e) => format!("{e:#}").contains("No decoder registered"),
        };
        if !no_decoder {
            decodable.push(type_name);
        }
    }
    decodable.sort();
    Ok(decodable)
}

// ---------------------------------------------------------------------------
// A game beside the runtime binary, and the engine running it
// ---------------------------------------------------------------------------

/// A folder of its own under the system's temporary folder, standing for the
/// directory of the runtime binary — removed when dropped.
pub(crate) struct GameDir(PathBuf);

impl GameDir {
    pub(crate) fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-sdk-run-default-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos())
        ));
        std::fs::create_dir_all(&root).expect("a scratch game directory");
        GameDir(root)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Writes `bytes` at `rel` under `<dir>/assets/`.
    pub(crate) fn asset(&self, rel: &str, bytes: &[u8]) {
        let path = self.0.join("assets").join(rel);
        std::fs::create_dir_all(path.parent().expect("an asset has a folder"))
            .expect("the asset's folder");
        std::fs::write(path, bytes).expect("the asset is written");
    }

    /// Packs `<dir>/project/assets/` into `<dir>/exe/`, signed by [`Self::signer`].
    ///
    /// Returns that binary directory, with nothing loose beside the pack.
    pub(crate) fn packed(&self, files: &[(&str, &[u8])]) -> PathBuf {
        let assets = self.project_assets(files);
        let exe_dir = self.0.join("exe");
        let signer = self.signer();
        crate::PackBuilder::new(&assets, &exe_dir)
            .with_signer(&signer)
            .build()
            .expect("the project packs");
        exe_dir
    }

    /// As [`Self::packed`], with no signer: the pack has no `manifest.bin`.
    pub(crate) fn packed_unsigned(&self, files: &[(&str, &[u8])]) -> PathBuf {
        let assets = self.project_assets(files);
        let exe_dir = self.0.join("exe");
        crate::PackBuilder::new(&assets, &exe_dir)
            .build()
            .expect("the project packs");
        exe_dir
    }

    /// Writes `files` under `<dir>/project/assets/`, which it returns.
    fn project_assets(&self, files: &[(&str, &[u8])]) -> PathBuf {
        let assets = self.0.join("project").join("assets");
        for (rel, bytes) in files {
            let path = assets.join(rel);
            std::fs::create_dir_all(path.parent().expect("an asset has a folder"))
                .expect("the asset's folder");
            std::fs::write(path, bytes).expect("the asset is written");
        }
        std::fs::create_dir_all(&assets).expect("the project's assets");
        assets
    }

    /// The key this game's packs are signed with, kept in
    /// `<dir>/signing/` — never in the home folder of whoever runs the tests.
    fn signer(&self) -> PackSigner {
        signer_beside(&self.0.join("exe")).expect("a signing key in the game's folder")
    }

    /// The public key of [`Self::signer`]: what the runtime of this game is
    /// stamped with.
    pub(crate) fn pack_key(&self) -> PackKey {
        self.signer().public_key()
    }
}

/// The signer of the pack in `exe_dir`, kept in `<exe_dir>/../signing/`.
fn signer_beside(exe_dir: &Path) -> Result<PackSigner> {
    let game = exe_dir
        .parent()
        .ok_or_else(|| anyhow!("{} has no parent", exe_dir.display()))?;
    PackSigner::load_or_create(&game.join("signing"))
}

/// The key the runtime binary in `exe_dir` carries: the one its pack was
/// signed with, as a build stamps it; none for a loose game.
fn pack_key_of(exe_dir: &Path) -> Option<PackKey> {
    exe_dir.join("data.pack").is_file().then(|| {
        signer_beside(exe_dir)
            .expect("the key the pack was signed with")
            .public_key()
    })
}

/// The seal error `error` carries, if any.
fn seal_error(error: &anyhow::Error) -> Option<PackSealError> {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<PackSealError>())
        .cloned()
}

impl Drop for GameDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        // The profiles and the user's files the engines of this test filed,
        // beside the game.
        let _ = std::fs::remove_dir_all(profiles_scratch());
        let _ = std::fs::remove_dir_all(user_folders_scratch());
    }
}

/// The folder the engines these tests boot file their machine profiles in.
///
/// One per test process (each test runs in its own), removed with the test's
/// game folders: never the profiles of whoever runs the tests.
pub(crate) fn profiles_scratch() -> PathBuf {
    std::env::temp_dir().join(format!(
        "khora-sdk-run-default-profiles-{}",
        std::process::id()
    ))
}

/// The folder the engines these tests boot keep the user's files in, such as the quarantine.
///
/// It stands for the process's home and data folders while they run, never
/// the home of whoever runs the tests. One per test process, removed with the
/// test's game folders.
fn user_folders_scratch() -> PathBuf {
    std::env::temp_dir().join(format!("khora-sdk-run-default-user-{}", std::process::id()))
}

/// The config of a runtime started without `runtime.json`, opening `scene`.
pub(crate) fn opening(scene: &str) -> RuntimeConfig {
    RuntimeConfig {
        default_scene: scene.to_owned(),
        ..RuntimeConfig::defaults()
    }
}

/// Boots the engine the runtime binary in `exe_dir` boots, running `app`.
///
/// Its runtime is filled in the order a window's start fills it, its game
/// installed as `run_default`'s closure installs it, a pack verified with the
/// key its build stamped ([`pack_key_of`]). Its machine profile is filed in
/// [`profiles_scratch`], its quarantine under [`user_folders_scratch`].
fn engine_with<A: EngineApp>(exe_dir: &Path, app: A) -> EngineCore<A> {
    std::env::set_var(khora_io::profiles::PROFILES_VAR, profiles_scratch());
    let user = user_folders_scratch();
    std::env::set_var("USERPROFILE", user.join("home"));
    std::env::set_var("HOME", user.join("home"));
    std::env::set_var("APPDATA", user.join("data"));
    std::env::set_var("XDG_DATA_HOME", user.join("data"));
    // In the order a window's start runs them: the engine's runtime, then
    // what `run_default`'s closure installs, then the boot.
    let key = pack_key_of(exe_dir);
    let mut runtime = crate::winit_adapters::engine_runtime();
    install_game(&mut runtime, exe_dir, key);
    let mut engine = EngineCore::<A>::new();
    engine.bootstrap_sealed(app, runtime, &GameSeal::new(exe_dir, key));
    engine
}

/// The engine running the default runtime app of the game in `exe_dir`.
fn runtime_engine(exe_dir: &Path, config: RuntimeConfig) -> EngineCore<DefaultRuntimeApp> {
    engine_with(
        exe_dir,
        DefaultRuntimeApp::at(exe_dir.to_path_buf(), config),
    )
}

/// One frame through the engine's own loop, then a pause so the background
/// work moves on.
fn frame<A: EngineApp>(engine: &mut EngineCore<A>) {
    engine.tick();
    std::thread::sleep(Duration::from_millis(10));
}

/// Frames until `done`, at most [`MAX_FRAMES`]; panics naming `what`.
pub(crate) fn frames_until<A: EngineApp>(
    engine: &mut EngineCore<A>,
    what: &str,
    mut done: impl FnMut(&mut EngineCore<A>) -> bool,
) {
    for _ in 0..MAX_FRAMES {
        frame(engine);
        if done(engine) {
            return;
        }
    }
    panic!("{what} within {MAX_FRAMES} frames");
}

fn resource<A: EngineApp, T: Clone + Send + Sync + 'static>(
    engine: &EngineCore<A>,
    what: &str,
) -> T {
    engine
        .runtime()
        .resources
        .get::<T>()
        .cloned()
        .unwrap_or_else(|| panic!("the engine installs {what} at boot"))
}

/// The asset service the engine serves.
pub(crate) fn served<A: EngineApp>(engine: &EngineCore<A>) -> Arc<Mutex<AssetService>> {
    engine
        .runtime()
        .services
        .get::<Arc<Mutex<AssetService>>>()
        .cloned()
        .expect("the runtime installs an asset service")
}

fn readiness<A: EngineApp>(engine: &EngineCore<A>) -> Arc<Readiness> {
    resource(engine, "Arc<Readiness>")
}

/// The engine's three hubs, read the way the runtime files with them.
#[derive(Clone)]
struct Hubs {
    index: Arc<IndexHub>,
    scene: Arc<SceneLoadHub>,
    compile: Arc<CompileHub>,
}

impl Hubs {
    fn of(runtime: &Runtime) -> Self {
        let get = |what: &str| -> String { format!("the engine installs {what} at boot") };
        Hubs {
            index: runtime
                .resources
                .get::<Arc<IndexHub>>()
                .cloned()
                .unwrap_or_else(|| panic!("{}", get("the index hub"))),
            scene: runtime
                .resources
                .get::<Arc<SceneLoadHub>>()
                .cloned()
                .unwrap_or_else(|| panic!("{}", get("the scene load hub"))),
            compile: runtime
                .resources
                .get::<Arc<CompileHub>>()
                .cloned()
                .unwrap_or_else(|| panic!("{}", get("the compile hub"))),
        }
    }

    /// Whether a project index filed is still in flight.
    fn indexing(&self) -> bool {
        (1..=TICKETS).any(|n| self.index.is_pending(IndexTicket(n)))
    }

    /// Whether a scene load filed is still in flight.
    fn loading(&self) -> bool {
        (1..=TICKETS).any(|n| self.scene.is_pending(LoadTicket(n)))
    }

    /// Whether a script compile filed is still in flight.
    fn compiling(&self) -> bool {
        (1..=TICKETS).any(|n| self.compile.is_pending(CompileTicket(n)))
    }
}

/// The names of the world's named entities, sorted.
fn names<A: EngineApp>(engine: &mut EngineCore<A>) -> Vec<String> {
    let world = engine.game_world_mut().expect("bootstrapped");
    let mut names: Vec<String> = world
        .iter_entities()
        .filter_map(|entity| {
            world
                .get_component::<Name>(entity)
                .map(|name| name.as_str().to_owned())
        })
        .collect();
    names.sort();
    names
}

/// The entity named `name`.
fn named<A: EngineApp>(engine: &mut EngineCore<A>, name: &str) -> Option<EntityId> {
    let world = engine.game_world_mut()?;
    world.iter_entities().find(|entity| {
        world
            .get_component::<Name>(*entity)
            .is_some_and(|n| n.as_str() == name)
    })
}

/// Field `field` of `entity`'s `behavior` row, as the World holds it.
fn int<A: EngineApp>(
    engine: &mut EngineCore<A>,
    entity: EntityId,
    behavior: &str,
    field: &str,
) -> Option<i64> {
    let world = engine.game_world_mut()?.inner_world();
    let key = world.components().key_named(behavior)?;
    world
        .declared_row(entity, key)?
        .into_iter()
        .find_map(|(name, value)| match (name.as_str(), value) {
            (name, ScriptValue::Int(value)) if name == field => Some(value),
            _ => None,
        })
}

/// The bytes of a scene holding one authored entity per name.
pub(crate) fn scene_bytes(entities: &[&str]) -> Vec<u8> {
    let mut world = GameWorld::new();
    for (i, name) in entities.iter().enumerate() {
        let entity = world.spawn((
            Transform::from_translation(Vec3::new(i as f32, 0.0, 0.0)),
            Name::new(*name),
        ));
        world
            .inner_world_mut()
            .mark_authored(entity)
            .expect("a scene's entities are authored");
    }
    SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the scene saves")
        .to_bytes()
}

/// The bytes of a scene holding [`WATCHMAN`], running the `Counter` its
/// scripts under `scripts` declare. The scene carries the declaration.
fn scene_with_a_counter(scripts: &Path) -> Vec<u8> {
    scene_running(scripts, "Counter", &[])
}

/// The bytes of a scene holding [`WATCHMAN`] running `behavior`, declared under
/// `scripts`, with `fields` as its values.
fn scene_running(scripts: &Path, behavior: &str, fields: &[(&str, ScriptValue)]) -> Vec<u8> {
    use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
    use khora_io::script::project_compiler::ProjectCompiler;

    let compiled = ProjectCompiler::default().compile_all(scripts);
    let mut world = GameWorld::new();
    let report = apply_declarations(
        world.inner_world_mut(),
        &mut DeclaredComponents::default(),
        &compiled.declarations,
    );
    assert!(
        report.registered.contains(&behavior.to_owned()),
        "the scripts declare `{behavior}`: {report:?}"
    );
    let entity = world.spawn((Transform::identity(), Name::new(WATCHMAN)));
    world
        .add_declared_component(entity, behavior, fields)
        .expect("the behaviour attaches");
    world
        .inner_world_mut()
        .mark_authored(entity)
        .expect("the watchman is authored");
    SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the scene saves")
        .to_bytes()
}

/// A loose game whose default scene holds [`WATCHMAN`] running [`COUNTER`],
/// from `assets/scripts/counter.erg`.
fn loose_game_with_a_counter(tag: &str) -> GameDir {
    let game = GameDir::new(tag);
    game.asset("scripts/counter.erg", COUNTER.as_bytes());
    let scene = scene_with_a_counter(&game.path().join("assets").join("scripts"));
    game.asset(DEFAULT_SCENE, &scene);
    game
}

// ---------------------------------------------------------------------------
// runtime.json
// ---------------------------------------------------------------------------

#[test]
fn runtime_json_written_by_the_editor_reads_back_field_for_field() {
    let cfg: RuntimeConfig =
        serde_json::from_str(WRITTEN_BY_THE_EDITOR).expect("the runtime reads it");

    assert_eq!(cfg.project_name, "Khora Demo");
    assert_eq!(cfg.default_scene, "scenes/default.kscene");
    assert_eq!(cfg.window_title.as_deref(), Some("Khora Demo"));
    assert_eq!(cfg.window_title(), "Khora Demo");
    assert_eq!(cfg.preset.as_deref(), Some("release"));
}

/// A `runtime.json` without a window title boots, the window titled after the project.
#[test]
fn runtime_json_without_a_window_title_titles_the_window_after_the_project() {
    let cfg: RuntimeConfig = serde_json::from_str(
        r#"{ "project_name": "Old Build", "default_scene": "scenes/a.kscene",
             "preset": "debug", "verify_integrity": false }"#,
    )
    .expect("an older runtime.json still reads");

    assert_eq!(cfg.window_title, None);
    assert_eq!(cfg.window_title(), "Old Build");
}

/// The scene the runtime loads when `runtime.json` does not name one is the
/// scene the editor saves by default.
#[test]
fn default_scene_path_is_the_one_the_editor_writes() {
    let from_empty: RuntimeConfig = serde_json::from_str("{}").expect("every field has a default");
    let written = fixture_field("default_scene");

    assert_eq!(
        from_empty.default_scene,
        written.as_str().unwrap_or_default()
    );
    assert_eq!(
        RuntimeConfig::defaults().default_scene,
        written.as_str().unwrap_or_default()
    );
}

// ---------------------------------------------------------------------------
// The asset service a runtime starts on
// ---------------------------------------------------------------------------

/// **A loose-files runtime starts on an empty service.**
///
/// Its `assets/` is walked off the frame once the engine runs, so the service
/// built before the boot indexes nothing and serves no project yet.
#[test]
fn a_loose_files_runtime_starts_on_an_empty_service() {
    let game = GameDir::new("loose-empty-start");
    for file in PROBES {
        game.asset(file, b"not a real asset");
    }

    let svc = build_asset_service(game.path(), Arc::new(MetricsRegistry::new()), None, None)
        .expect("a loose-files runtime starts, with no key: nothing is verified");

    assert_eq!(
        svc.index().asset_count(),
        0,
        "the loose files were walked before the engine ran"
    );
    assert_eq!(svc.project_root(), None, "a project is served already");
}

/// **A loose-files runtime registers every decoder**, once its directory's
/// open has landed: every type a loose project holds decodes.
#[test]
fn a_loose_files_runtime_registers_every_decoder() -> Result<()> {
    let game = GameDir::new("loose-decoders");
    for file in PROBES {
        game.asset(file, b"not a real asset");
    }
    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    let svc = served(&engine);
    frames_until(&mut engine, "the directory's open did not land", |_| {
        svc.lock()
            .is_ok_and(|svc| svc.project_root() == Some(game.path()))
    });

    let decodable = decodable_types(&mut svc.lock().expect("the service's lock"))?;

    assert_eq!(decodable, DECODABLE);
    Ok(())
}

/// The runtime reads the asset-identity registry the editor writes.
///
/// A scene renamed in the editor keeps the UUID every reference to it stored,
/// so a loose-files runtime, once its open landed, finds it under that UUID,
/// not the one its new path derives. The registry sits in `.khora/` beside
/// `assets/`, as in a project.
#[test]
fn a_loose_files_runtime_resolves_the_uuids_the_registry_froze() -> Result<()> {
    let game = GameDir::new("loose-registry");
    game.asset("scenes/renamed.kscene", b"scene bytes");
    let frozen = AssetUUID::new_v5("scenes/original.kscene");
    let mut registry = crate::AssetIdRegistry::load_or_unread(&crate::trust::FileGuard::new(
        game.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ));
    registry.freeze("scenes/renamed.kscene", frozen);
    registry.save()?;

    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    let svc = served(&engine);
    frames_until(&mut engine, "the directory's open did not land", |_| {
        svc.lock()
            .is_ok_and(|svc| svc.project_root() == Some(game.path()))
    });
    let mut svc = svc.lock().expect("the service's lock");
    let by_frozen = svc.load_raw(&frozen).ok();
    let by_path = svc
        .index()
        .get_metadata(&AssetUUID::new_v5("scenes/renamed.kscene"))
        .is_some();

    assert_eq!(
        by_frozen.as_deref(),
        Some(&b"scene bytes"[..]),
        "the frozen UUID does not resolve to the renamed scene"
    );
    assert!(
        !by_path,
        "the renamed scene is indexed under its path-derived UUID"
    );
    Ok(())
}

/// The start-up error for nothing beside the binary reads as one sentence.
///
/// The source line break is a `\` continuation, not a run of spaces inside the
/// message.
#[test]
fn the_nothing_to_load_error_has_no_run_of_spaces() -> Result<()> {
    let dir = scratch_dir("nothing-to-load")?;
    let err = build_asset_service(&dir, Arc::new(MetricsRegistry::new()), None, None)
        .err()
        .map(|e| format!("{e:#}"));
    let _ = std::fs::remove_dir_all(&dir);

    let message = err.expect("an empty directory cannot start");
    assert!(
        !message.contains("  "),
        "the message carries the source indentation: {message:?}"
    );
    assert!(
        message.contains("and no `assets/` next to the binary"),
        "{message:?}"
    );
    Ok(())
}

/// A packed runtime, its pack signed and its key stamped, registers the same
/// decoders as a loose-files one.
#[test]
fn a_packed_runtime_registers_every_decoder() -> Result<()> {
    let game = GameDir::new("packed-decoders");
    let probes: Vec<(&str, &[u8])> = PROBES
        .iter()
        .map(|file| (*file, b"not a real asset".as_slice()))
        .collect();
    let exe_dir = game.packed(&probes);

    let mut svc = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )?;

    assert_eq!(decodable_types(&mut svc)?, DECODABLE);
    Ok(())
}

// ---------------------------------------------------------------------------
// Signed packs
// ---------------------------------------------------------------------------

/// The scene and the texture of the packs the seal tests build.
pub(crate) const SEALED: &[(&str, &[u8])] = &[
    ("scenes/sealed.kscene", b"sealed scene bytes"),
    ("textures/sealed.png", b"sealed texture bytes"),
];

/// **A signed pack starts the runtime.**
///
/// Built with a signer and run with its key, the service starts on the pack and
/// an asset of it loads, its bytes as packed.
#[test]
fn a_signed_pack_starts_the_runtime() {
    let game = GameDir::new("signed-starts");
    let exe_dir = game.packed(SEALED);

    let mut svc = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .unwrap_or_else(|e| panic!("a signed pack starts the runtime: {e:#}"));

    assert_eq!(svc.index().asset_count(), SEALED.len());
    assert_eq!(
        svc.load_raw(&AssetUUID::new_v5("scenes/sealed.kscene"))
            .expect("the scene loads")
            .as_slice(),
        b"sealed scene bytes"
    );
}

/// **An unsigned pack is refused.**
///
/// A runtime beside `data.pack` and `index.bin` does not start when there is no
/// `manifest.bin` (`Missing`), nor when `manifest.bin` is a bare, unsigned
/// manifest (`Malformed`): never a warning and a run left unverified.
#[test]
fn an_unsigned_pack_is_refused() {
    let game = GameDir::new("unsigned-refused");
    let exe_dir = game.packed_unsigned(SEALED);
    let key = game.pack_key();
    assert!(
        !exe_dir.join("manifest.bin").exists(),
        "a build without a signer wrote a manifest"
    );

    let missing = build_asset_service(&exe_dir, Arc::new(MetricsRegistry::new()), None, Some(key))
        .err()
        .expect("a pack with no manifest.bin is refused");
    assert_eq!(
        seal_error(&missing),
        Some(PackSealError::Missing),
        "{missing:#}"
    );

    let mut bare = PackManifest::new();
    for (rel, bytes) in SEALED {
        bare.insert(AssetUUID::new_v5(rel), bytes);
    }
    std::fs::write(
        exe_dir.join("manifest.bin"),
        bare.encode().expect("the bare manifest encodes"),
    )
    .expect("the bare manifest is written");
    let unsigned = build_asset_service(&exe_dir, Arc::new(MetricsRegistry::new()), None, Some(key))
        .err()
        .expect("a pack with an unsigned manifest.bin is refused");
    assert!(
        matches!(seal_error(&unsigned), Some(PackSealError::Malformed(_))),
        "{unsigned:#}"
    );
}

/// **A runtime refuses a pack signed by another key.**
///
/// The pack verified with a key other than the one it was signed with does not
/// start the runtime (`BadSignature`).
#[test]
fn a_runtime_refuses_a_pack_signed_by_another_key() {
    let game = GameDir::new("other-key-refused");
    let exe_dir = game.packed(SEALED);
    let other = PackSigner::load_or_create(&game.path().join("other-signing"))
        .expect("another signing key")
        .public_key();
    assert_ne!(other, game.pack_key(), "two signing folders made one key");

    let refused = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(other),
    )
    .err()
    .expect("a pack signed by another key is refused");
    assert_eq!(
        seal_error(&refused),
        Some(PackSealError::BadSignature),
        "{refused:#}"
    );
}

/// **A runtime with no stamped key refuses a pack**: a signed pack, but a
/// runtime binary that carries no key, does not start (`Unstamped`).
#[test]
fn a_runtime_with_no_stamped_key_refuses_a_pack() {
    let game = GameDir::new("unstamped-refused");
    let exe_dir = game.packed(SEALED);

    let refused = build_asset_service(&exe_dir, Arc::new(MetricsRegistry::new()), None, None)
        .err()
        .expect("a runtime with no key refuses a pack");
    assert_eq!(
        seal_error(&refused),
        Some(PackSealError::Unstamped),
        "{refused:#}"
    );
}

/// **A runtime refuses a pack whose index changed.**
///
/// The `index.bin` of another pack of the same files, of other sizes, put in
/// place of the one the manifest was signed over, does not start the runtime
/// (`IndexChanged`).
#[test]
fn a_runtime_refuses_a_pack_whose_index_changed() {
    let game = GameDir::new("index-changed");
    let exe_dir = game.packed(SEALED);
    let other_game = GameDir::new("index-changed-other");
    let other_exe = other_game.packed_unsigned(&[
        (
            "scenes/sealed.kscene",
            b"another scene, longer than the first",
        ),
        ("textures/sealed.png", b"another texture"),
    ]);
    let other_index = std::fs::read(other_exe.join("index.bin")).expect("the other index");
    assert_ne!(
        std::fs::read(exe_dir.join("index.bin")).expect("the signed index"),
        other_index,
        "the two indexes are the same"
    );
    std::fs::write(exe_dir.join("index.bin"), other_index).expect("the index is replaced");

    let refused = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .err()
    .expect("a pack whose index changed is refused");
    assert_eq!(
        seal_error(&refused),
        Some(PackSealError::IndexChanged),
        "{refused:#}"
    );
}

/// **A tampered pack entry fails its load.**
///
/// One byte of the scene's bytes in `data.pack` changed after the build; the
/// seal still holds (the manifest and the index are untouched), so the runtime
/// starts, but the scene's load is refused against the manifest's hash. The
/// texture, untouched, loads.
#[test]
fn a_tampered_pack_entry_fails_its_load() {
    let game = GameDir::new("entry-tampered");
    let exe_dir = game.packed(SEALED);
    let pack_path = exe_dir.join("data.pack");
    let mut pack = std::fs::read(&pack_path).expect("data.pack reads");
    // The entries are packed in path order, uncompressed: the scene's
    // bytes come first after the header.
    pack[crate::PACK_HEADER_SIZE as usize] ^= 0xFF;
    std::fs::write(&pack_path, pack).expect("data.pack is rewritten");

    let mut svc = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .unwrap_or_else(|e| panic!("the seal holds, the runtime starts: {e:#}"));

    assert!(
        svc.load_raw(&AssetUUID::new_v5("scenes/sealed.kscene"))
            .is_err(),
        "a tampered entry loaded"
    );
    assert_eq!(
        svc.load_raw(&AssetUUID::new_v5("textures/sealed.png"))
            .expect("the untouched texture loads")
            .as_slice(),
        b"sealed texture bytes"
    );
}

/// **A stamped runtime refuses loose assets in place of its pack.**
///
/// A built game — its binary stamped with a key, its `data.pack` and
/// `manifest.bin` still beside it — whose `index.bin` was taken away and an
/// `assets/` folder put beside it does not start on those loose files,
/// unverified. A stamped binary is a built game, always packed: the loose run
/// left unverified is a dev run, whose binary carries no key.
#[test]
fn a_stamped_runtime_refuses_loose_assets_in_place_of_its_pack() {
    let game = GameDir::new("stamped-loose");
    let exe_dir = game.packed(SEALED);
    let key = game.pack_key();
    std::fs::remove_file(exe_dir.join("index.bin")).expect("index.bin is taken away");
    let planted = exe_dir.join("assets").join("scenes").join("sealed.kscene");
    std::fs::create_dir_all(planted.parent().expect("a folder")).expect("the folder");
    std::fs::write(&planted, b"a scene the build never signed").expect("the planted scene");

    let checked = check_pack_seal(&exe_dir, Some(key));
    let served = build_asset_service(&exe_dir, Arc::new(MetricsRegistry::new()), None, Some(key));

    assert!(
        checked.is_err(),
        "a stamped runtime passed its seal check over loose assets"
    );
    assert!(
        served.is_err(),
        "a stamped runtime serves loose assets in place of its pack"
    );
}

/// **A sealed game compiles no script left beside its pack.**
///
/// A packed game, its pack signed and its key stamped, with an
/// `assets/scripts/` folder holding a script put beside the binary after the
/// build. Nothing the build did not sign runs: no compile is filed, and the
/// script's behaviour is never declared.
#[test]
fn a_sealed_game_compiles_no_script_left_beside_its_pack() {
    let game = GameDir::new("sealed-loose-script");
    let exe_dir = game.packed(SEALED);
    let planted = exe_dir.join("assets").join("scripts").join("counter.erg");
    std::fs::create_dir_all(planted.parent().expect("a folder")).expect("the folder");
    std::fs::write(&planted, COUNTER).expect("the planted script");

    let mut engine = runtime_engine(&exe_dir, opening("scenes/missing.kscene"));
    let filed = Hubs::of(engine.runtime()).compiling();
    frames_until(&mut engine, "the sealed runtime was not ready", |engine| {
        readiness(engine).poll(engine.runtime(), Instant::now()) == ReadinessState::Ready
    });
    for _ in 0..5 {
        frame(&mut engine);
    }
    let declared = engine
        .game_world_mut()
        .expect("bootstrapped")
        .inner_world()
        .components()
        .key_named("Counter")
        .is_some();

    assert!(
        !filed,
        "a script beside the sealed pack was filed to compile"
    );
    assert!(
        !declared,
        "a script beside the sealed pack declared its behaviour"
    );
}

/// **A packed game runs its scripts**, compiled from its pack.
///
/// The pack holds `scripts/counter.erg` and a default scene running it; the
/// project is gone from the disk. Once `setup` returned, the compile of the
/// pack's modules is in flight, recorded as mounted under the pack; frames
/// later the counter runs.
#[test]
fn a_packed_game_runs_its_scripts() {
    let game = GameDir::new("packed-scripts");
    let assets = game.project_assets(&[("scripts/counter.erg", COUNTER.as_bytes())]);
    let scene = scene_with_a_counter(&assets.join("scripts"));
    let exe_dir = game.packed(&[(DEFAULT_SCENE, scene.as_slice())]);
    std::fs::remove_dir_all(game.path().join("project")).expect("the project is taken away");

    let mut engine = runtime_engine(&exe_dir, opening(DEFAULT_SCENE));
    let hubs = Hubs::of(engine.runtime());
    let mounted: Arc<crate::scripts::MountedScripts> = resource(&engine, "the mounted scripts");

    assert!(
        hubs.compiling(),
        "setup returned with no compile of the pack's scripts in flight"
    );
    assert_eq!(
        mounted.modules_of(&exe_dir.join("data.pack")),
        std::collections::BTreeSet::from(["counter.erg".to_owned()]),
        "the pack's modules are not recorded as mounted under the pack"
    );
    let mut watchman = None;
    frames_until(&mut engine, "the packed counter did not run", |engine| {
        if watchman.is_none() {
            watchman = named(engine, WATCHMAN);
        }
        watchman.is_some_and(|entity| {
            int(engine, entity, "Counter", "older").is_some_and(|count| count >= 1)
        })
    });
}

/// **A refused pack entry is in the run's refusals and its problems.**
///
/// A packed game whose `textures/lies.png` holds no image: once the engine
/// booted as the runtime boots it, its load is refused, quarantined in the
/// run's own refusals and shown with the run's problems.
#[test]
fn a_refused_pack_entry_is_in_the_runs_refusals_and_problems() {
    use crate::khora_core::problems::{ProblemSource, Problems};
    use crate::khora_core::renderer::api::resource::CpuTexture;
    use khora_core::sync::LockExt;
    use khora_io::trust::Refusals;

    let game = GameDir::new("packed-refusal");
    let exe_dir = game.packed(&[("textures/lies.png", b"no image at all".as_slice())]);

    let engine = runtime_engine(&exe_dir, opening("scenes/missing.kscene"));
    let refusals: Arc<Refusals> = resource(&engine, "the run's refusals");
    let problems: Arc<Problems> = resource(&engine, "the run's problems");
    let loaded = served(&engine)
        .lock_recovered()
        .load::<CpuTexture>(&AssetUUID::new_v5("textures/lies.png"))
        .map(|_| ());

    assert!(loaded.is_err(), "bytes that are no image loaded");
    assert!(
        refusals
            .quarantined()
            .iter()
            .any(|refusal| refusal.path.ends_with("lies.png")),
        "the refusal is not in the run's refusals: {:?}",
        refusals.quarantined()
    );
    assert!(
        problems
            .of_source(&ProblemSource::Security)
            .iter()
            .any(|problem| problem
                .module
                .as_deref()
                .is_some_and(|m| m.ends_with("lies.png"))),
        "the refusal is not among the run's problems: {:?}",
        problems.all()
    );
}

/// The triangle a packed glTF's buffer holds, and the one of the decoy
/// buffer left beside the runtime binary.
const PACKED_TRIANGLE: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
const DECOY_TRIANGLE: [[f32; 3]; 3] = [[7.0, 7.0, 7.0], [8.0, 7.0, 7.0], [7.0, 8.0, 7.0]];

/// A buffer holding `corners` as three `f32` VEC3.
fn triangle_buffer(corners: &[[f32; 3]; 3]) -> Vec<u8> {
    corners
        .iter()
        .flatten()
        .flat_map(|c| c.to_le_bytes())
        .collect()
}

/// **A packed game reads a glTF's buffers inside its pack.**
///
/// The runtime beside a pack holding `models/tri.gltf` and its `models/tri.bin`
/// decodes the pack's triangle, though a `models/tri.bin` holding another
/// triangle sits beside the binary — nothing loose beside the binary is read.
#[test]
fn a_packed_gltf_reads_its_buffers_inside_the_pack() {
    let game = GameDir::new("packed-gltf");
    let gltf = serde_json::to_vec(&serde_json::json!({
        "asset": { "version": "2.0" },
        "buffers": [ { "uri": "tri.bin", "byteLength": 36 } ],
        "bufferViews": [ { "buffer": 0, "byteOffset": 0, "byteLength": 36 } ],
        "accessors": [ {
            "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
            "min": [0.0, 0.0, 0.0], "max": [8.0, 8.0, 7.0],
        } ],
        "meshes": [ { "primitives": [ { "attributes": { "POSITION": 0 } } ] } ],
        "nodes": [ { "mesh": 0 } ],
        "scenes": [ { "nodes": [0] } ],
        "scene": 0,
    }))
    .expect("the glTF serialises");
    let exe_dir = game.packed(&[
        ("models/tri.gltf", &gltf),
        ("models/tri.bin", &triangle_buffer(&PACKED_TRIANGLE)),
    ]);
    std::fs::create_dir_all(exe_dir.join("models")).expect("the decoy's folder");
    std::fs::write(
        exe_dir.join("models").join("tri.bin"),
        triangle_buffer(&DECOY_TRIANGLE),
    )
    .expect("the decoy is written");

    let mut svc = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .expect("the packed game's asset service");
    let mesh = svc
        .load::<Mesh>(&AssetUUID::new_v5("models/tri.gltf"))
        .unwrap_or_else(|e| panic!("the packed glTF decodes: {e:#}"));
    let expected: Vec<Vec3> = PACKED_TRIANGLE
        .iter()
        .map(|&[x, y, z]| Vec3::new(x, y, z))
        .collect();
    assert_eq!(
        mesh.positions, expected,
        "the buffer read is the pack's, not the one beside the binary"
    );
}

/// **An `index.bin` over its limit is refused before it is read.**
///
/// The runtime beside a pack whose `index.bin` is past 256 MiB does not start
/// on it — the error names the index — rather than reading it whole.
#[test]
fn an_index_over_its_limit_is_refused_before_it_is_read() {
    let game = GameDir::new("index-over-its-limit");
    let exe_dir = game.packed(&[("shaders/fine.wgsl", b"// fine\n")]);
    std::fs::OpenOptions::new()
        .write(true)
        .open(exe_dir.join("index.bin"))
        .and_then(|file| file.set_len((256 << 20) + 1))
        .expect("index.bin is lengthened past its limit");

    let refused = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .err()
    .map(|e| format!("{e:#}"))
    .expect("an index past 256 MiB is refused");
    assert!(
        refused.contains("index.bin"),
        "the error names the index: {refused}"
    );
}

/// The whole numbers written in `text`, in order.
fn numbers_in(text: &str) -> Vec<u64> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter_map(|run| run.parse().ok())
        .collect()
}

/// **A pack whose header counts other entries than its index is refused.**
///
/// The `index.bin` of a pack holding only the scene, signed again with the
/// game's key, put in place of the two-entry index: the seal holds, but
/// `data.pack`'s header still counts 2 entries against the index's 1. The
/// runtime does not start, and the error names both counts.
#[test]
fn a_pack_whose_index_lost_an_entry_is_refused_naming_both_counts() {
    let game = GameDir::new("count-index-short");
    let exe_dir = game.packed(SEALED);
    let other_game = GameDir::new("count-index-short-other");
    let other_exe = other_game.packed_unsigned(&SEALED[..1]);
    let shorter_index = std::fs::read(other_exe.join("index.bin")).expect("the shorter index");
    let mut manifest = PackManifest::new();
    let (rel, bytes) = SEALED[0];
    manifest.insert(AssetUUID::new_v5(rel), bytes);
    let resealed = game
        .signer()
        .sign(&manifest, &shorter_index)
        .and_then(|signed| signed.encode())
        .expect("the manifest is signed again over the shorter index");
    std::fs::write(exe_dir.join("index.bin"), &shorter_index).expect("the index is replaced");
    std::fs::write(exe_dir.join("manifest.bin"), resealed).expect("the manifest is replaced");

    let refused = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .err()
    .expect("a pack whose header counts 2 entries over an index of 1 is refused");
    assert_eq!(
        seal_error(&refused),
        None,
        "refused for its count, not its seal: {refused:#}"
    );
    let numbers = numbers_in(&format!("{refused:#}"));
    assert!(
        numbers.contains(&2) && numbers.contains(&1),
        "the error names the header's 2 and the index's 1: {refused:#}"
    );
}

/// **A pack whose header count was rewritten is refused.**
///
/// The header of a signed two-entry pack is rewritten to count 7 entries; the
/// header is outside the seal, which holds. The runtime does not start, and
/// the error names both counts.
#[test]
fn a_pack_whose_header_count_was_rewritten_is_refused_naming_both_counts() {
    let game = GameDir::new("count-header-rewritten");
    let exe_dir = game.packed(SEALED);
    let pack_path = exe_dir.join("data.pack");
    let mut pack = std::fs::read(&pack_path).expect("data.pack reads");
    // `asset_count` is the little-endian u32 at bytes 12..16 of the header.
    pack[12..16].copy_from_slice(&7u32.to_le_bytes());
    std::fs::write(&pack_path, pack).expect("data.pack is rewritten");

    let refused = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    )
    .err()
    .expect("a pack whose header counts 7 entries over an index of 2 is refused");
    assert_eq!(
        seal_error(&refused),
        None,
        "refused for its count, not its seal: {refused:#}"
    );
    let numbers = numbers_in(&format!("{refused:#}"));
    assert!(
        numbers.contains(&7) && numbers.contains(&(SEALED.len() as u64)),
        "the error names the header's 7 and the index's {}: {refused:#}",
        SEALED.len()
    );
}

/// **A pack built from a project whose renamed asset's old path was reused starts the runtime.**
///
/// `textures/hero.png` is renamed `textures/hero_old.png` in the editor, which
/// freezes the old path's UUID onto the new one, then a new
/// `textures/hero.png` is created: both paths resolve to one UUID. The pack is
/// built and signed from that one project, so its header and index come from
/// one build, and the runtime starts on it.
#[test]
fn a_pack_whose_paths_share_a_uuid_after_a_rename_starts_the_runtime() {
    let game = GameDir::new("count-rename-reused");
    let project = game.path().join("project");
    let mut registry = crate::AssetIdRegistry::load_or_unread(&crate::trust::FileGuard::new(
        &project,
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ));
    registry.rename("textures/hero.png", "textures/hero_old.png");
    registry.save().expect("the registry saves");
    let exe_dir = game.packed(&[
        ("scenes/sealed.kscene", b"sealed scene bytes"),
        ("textures/hero_old.png", b"the renamed texture"),
        ("textures/hero.png", b"the new texture at the old path"),
    ]);

    let started = build_asset_service(
        &exe_dir,
        Arc::new(MetricsRegistry::new()),
        None,
        Some(game.pack_key()),
    );

    if let Err(refused) = started {
        panic!("a pack built from one project is refused: {refused:#}");
    }
}

// ---------------------------------------------------------------------------
// Starting by ticket
// ---------------------------------------------------------------------------

/// **A loose runtime is indexed off the frame.**
///
/// Once `setup` returned, the engine serves an empty service and the
/// directory's open is in flight; the startup waits. Frames later the open
/// lands behind the same handle: the service serves the directory, its files
/// under the ids the registry gives them.
#[test]
fn a_loose_runtime_is_indexed_off_the_frame() {
    let game = GameDir::new("indexed-off-the-frame");
    game.asset("meshes/hero.obj", TRIANGLE);
    game.asset("meshes/renamed.obj", TRIANGLE);
    let frozen = AssetUUID::new_v5("meshes/original.obj");
    let mut registry = crate::AssetIdRegistry::load_or_unread(&crate::trust::FileGuard::new(
        game.path(),
        crate::trust::Trust::Project,
        crate::trust::Refusals::detached(),
    ));
    registry.freeze("meshes/renamed.obj", frozen);
    registry.save().expect("the registry saves");

    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    let svc = served(&engine);
    let hubs = Hubs::of(engine.runtime());

    {
        let svc = svc.lock().expect("the service's lock");
        assert_eq!(
            svc.index().asset_count(),
            0,
            "setup walked the directory on the frame"
        );
        assert_eq!(svc.project_root(), None, "a project is served already");
    }
    assert!(hubs.indexing(), "setup filed no open of the directory");
    assert!(
        matches!(
            readiness(&engine).poll(engine.runtime(), Instant::now()),
            ReadinessState::Waiting(_)
        ),
        "the startup does not wait on the open"
    );

    frames_until(&mut engine, "the directory's open did not land", |_| {
        !hubs.indexing()
    });

    assert!(
        Arc::ptr_eq(&served(&engine), &svc),
        "the open did not land behind the handle the engine serves by"
    );
    let svc = svc.lock().expect("the service's lock");
    assert_eq!(
        svc.project_root(),
        Some(game.path()),
        "the open landed, and the engine does not serve the directory"
    );
    assert!(
        svc.index()
            .get_metadata(&AssetUUID::new_v5("meshes/hero.obj"))
            .is_some(),
        "the directory's mesh is not served"
    );
    assert!(
        svc.index().get_metadata(&frozen).is_some(),
        "the renamed mesh is not served under the id the registry froze"
    );
    assert!(
        svc.index()
            .get_metadata(&AssetUUID::new_v5("meshes/renamed.obj"))
            .is_none(),
        "the renamed mesh is served under its path-derived id"
    );
}

/// **A loose runtime opens its default scene by ticket, once its open landed.**
///
/// Once `setup` returned, the world holds no entity and no scene load is filed
/// yet: the scene is not indexed. Frames later the scene's entities are in the
/// world.
#[test]
fn the_runtime_opens_its_default_scene_by_ticket_from_loose_files() {
    let game = GameDir::new("scene-loose");
    game.asset(DEFAULT_SCENE, &scene_bytes(&["Hero", "Door"]));

    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    let hubs = Hubs::of(engine.runtime());

    assert!(
        names(&mut engine).is_empty(),
        "setup loaded the scene on the frame: {:?}",
        names(&mut engine)
    );
    assert!(
        hubs.indexing(),
        "the directory's open is not in flight after setup"
    );
    assert!(
        !hubs.loading(),
        "the scene was filed before the directory's open landed"
    );

    frames_until(&mut engine, "the default scene did not land", |engine| {
        names(engine) == ["Door", "Hero"]
    });
}

/// **A packed runtime opens its default scene by ticket, filed in `setup`.**
///
/// The pack's index is read before the boot, so nothing is indexed and the
/// load is in flight once `setup` returned, the world still empty. Frames
/// later the scene's entities are in the world.
#[test]
fn the_runtime_opens_its_default_scene_by_ticket_from_a_pack() {
    let game = GameDir::new("scene-packed");
    let scene = scene_bytes(&["Hero", "Door"]);
    let exe_dir = game.packed(&[(DEFAULT_SCENE, scene.as_slice())]);

    let mut engine = runtime_engine(&exe_dir, opening(DEFAULT_SCENE));
    let hubs = Hubs::of(engine.runtime());

    assert!(
        names(&mut engine).is_empty(),
        "setup loaded the scene on the frame: {:?}",
        names(&mut engine)
    );
    assert!(!hubs.indexing(), "a pack filed an index");
    assert!(hubs.loading(), "setup filed no load of the scene");

    frames_until(&mut engine, "the default scene did not land", |engine| {
        names(engine) == ["Door", "Hero"]
    });
}

/// **A runtime opens its renamed default scene, loose or packed.**
///
/// The scene at the default path holds the UUID the registry froze for it:
/// the runtime finds it by its path under that UUID.
#[test]
fn a_runtime_opens_its_renamed_default_scene() {
    let game = GameDir::new("scene-renamed");
    let scene = scene_bytes(&["Hero", "Door"]);
    game.asset(DEFAULT_SCENE, &scene);
    for project in [game.path().to_path_buf(), game.path().join("project")] {
        let mut registry = crate::AssetIdRegistry::load_or_unread(&crate::trust::FileGuard::new(
            &project,
            crate::trust::Trust::Project,
            crate::trust::Refusals::detached(),
        ));
        registry.rename("scenes/original.kscene", DEFAULT_SCENE);
        registry.save().expect("the registry saves");
    }
    let exe_dir = game.packed(&[(DEFAULT_SCENE, scene.as_slice())]);

    for (kind, dir) in [("loose", game.path()), ("packed", exe_dir.as_path())] {
        let mut engine = runtime_engine(dir, opening(DEFAULT_SCENE));
        frames_until(
            &mut engine,
            &format!("the {kind} renamed default scene did not land"),
            |engine| names(engine) == ["Door", "Hero"],
        );
    }
}

/// **A runtime without its default scene starts empty, loose or packed.**
///
/// Nothing is filed for the scene, the startup waits on nothing but the
/// directory's open, and is ready with the world empty.
#[test]
fn a_runtime_without_its_default_scene_starts_empty() {
    let game = GameDir::new("no-scene");
    game.asset("meshes/hero.obj", TRIANGLE);
    let exe_dir = game.packed(&[("meshes/hero.obj", TRIANGLE)]);

    for (kind, dir, waited) in [("loose", game.path(), 1), ("packed", exe_dir.as_path(), 0)] {
        let mut engine = runtime_engine(dir, opening("scenes/missing.kscene"));
        let hubs = Hubs::of(engine.runtime());
        frames_until(
            &mut engine,
            &format!("the {kind} runtime was not ready"),
            |engine| {
                readiness(engine).poll(engine.runtime(), Instant::now()) == ReadinessState::Ready
            },
        );
        for _ in 0..5 {
            frame(&mut engine);
        }

        assert!(!hubs.loading(), "{kind}: a scene load is in flight");
        assert_eq!(
            readiness(&engine).progress(engine.runtime()),
            ReadinessProgress {
                landed: waited,
                waited
            },
            "{kind}: the startup waited on something else than the directory's open"
        );
        assert!(
            names(&mut engine).is_empty(),
            "{kind}: the world is not empty: {:?}",
            names(&mut engine)
        );
        assert_eq!(
            engine
                .game_world_mut()
                .expect("bootstrapped")
                .iter_entities()
                .count(),
            0,
            "{kind}: the world is not empty"
        );
    }
}

/// **The runtime compiles its scripts by ticket.**
///
/// Once `setup` returned, the compile of `assets/scripts/` is in flight. Frames
/// later it has landed, and the counter of the default scene — loaded with its
/// declaration before its program — runs.
#[test]
fn the_runtime_compiles_its_scripts_by_ticket() {
    let game = loose_game_with_a_counter("scripts-by-ticket");

    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    let hubs = Hubs::of(engine.runtime());

    assert!(
        hubs.compiling(),
        "setup returned with no compile in flight: the scripts were compiled \
         before it, or not filed"
    );

    let mut watchman = None;
    frames_until(&mut engine, "the counter did not run", |engine| {
        if watchman.is_none() {
            watchman = named(engine, WATCHMAN);
        }
        watchman.is_some_and(|entity| {
            int(engine, entity, "Counter", "older").is_some_and(|count| count >= 1)
        })
    });
    assert!(
        !hubs.compiling(),
        "the counter ran before its compile landed"
    );
}

/// **The stamps a loose game's scripts spawn are those its directory holds.**
///
/// The catalog a script's `Spawn` is checked against was filled at boot from
/// the asset service as it was then, empty for loose files; once the open
/// landed, it follows the service the open swaps in, as it holds a packed
/// game's stamps from the start.
#[test]
fn a_loose_runtime_spawns_the_stamps_its_directory_holds() {
    use crate::khora_data::scene::StampCatalog;

    const STAMP: &str = "stamps/crate.kstamp";
    let game = GameDir::new("stamp-catalog");
    game.asset(STAMP, b"stamp bytes");
    game.asset(DEFAULT_SCENE, &scene_bytes(&["Hero"]));
    let exe_dir = game.packed(&[
        (STAMP, b"stamp bytes".as_slice()),
        (DEFAULT_SCENE, scene_bytes(&["Hero"]).as_slice()),
    ]);

    for (kind, dir) in [("packed", exe_dir.as_path()), ("loose", game.path())] {
        let mut engine = runtime_engine(dir, opening(DEFAULT_SCENE));
        frames_until(
            &mut engine,
            &format!("the {kind} runtime was not ready"),
            |engine| {
                readiness(engine).poll(engine.runtime(), Instant::now()) == ReadinessState::Ready
            },
        );
        assert!(
            served(&engine)
                .lock()
                .expect("the service's lock")
                .index()
                .get_metadata(&AssetUUID::new_v5(STAMP))
                .is_some(),
            "{kind}: the service does not index the stamp"
        );

        let catalog: StampCatalog = resource(&engine, "the stamp catalog");
        assert!(
            catalog.holds(AssetUUID::new_v5(STAMP)),
            "{kind}: the service serves the stamp, and a script may not spawn it"
        );
    }
}

/// The bytes of a stamp holding one authored entity named `name`.
fn stamp_bytes(name: &str) -> Vec<u8> {
    use crate::khora_data::scene::{capture_subtree, write_scene_file, CompactEncoding};

    let mut world = GameWorld::new();
    let entity = world.spawn((Transform::identity(), Name::new(name)));
    world
        .inner_world_mut()
        .mark_authored(entity)
        .expect("a stamp's entities are authored");
    let record = capture_subtree(world.inner_world(), entity).expect("the stamp captures");
    write_scene_file(&record, &CompactEncoding)
        .expect("the stamp writes")
        .to_bytes()
}

/// The bytes of a scene holding one imprint of the stamp at `stamp`, whose
/// bytes are `bytes`.
fn scene_with_an_imprint(stamp: &str, bytes: &[u8]) -> Vec<u8> {
    use crate::khora_data::scene::{lay_stamp, read_scene_file, StampSource};

    struct One(AssetUUID, crate::khora_data::scene::SceneRecord);
    impl StampSource for One {
        fn stamp(&self, id: AssetUUID) -> Result<crate::khora_data::scene::SceneRecord, String> {
            (id == self.0)
                .then(|| self.1.clone())
                .ok_or_else(|| format!("no stamp {id:?}"))
        }
    }
    let file = crate::SceneFile::from_bytes(bytes).expect("the stamp reads");
    let record = read_scene_file(&file).expect("the stamp's record");
    let stamps = Arc::new(One(AssetUUID::new_v5(stamp), record));

    let mut world = GameWorld::new();
    lay_stamp(
        world.inner_world_mut(),
        AssetUUID::new_v5(stamp),
        stamps.as_ref(),
    )
    .expect("the stamp instantiates");
    SerializationService::with_stamps(stamps)
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the scene saves")
        .to_bytes()
}

/// **The default scene's imprints are read from the game's stamps.**
///
/// Loose or packed: a loose game's scene is filed once its open landed, so its
/// imprints are expanded from the directory the open swapped in, not from the
/// empty service the engine booted with.
#[test]
fn the_default_scene_expands_its_imprints_from_the_games_stamps() {
    const STAMP: &str = "stamps/crate.kstamp";
    let game = GameDir::new("scene-stamps");
    let stamp = stamp_bytes("Crate");
    let scene = scene_with_an_imprint(STAMP, &stamp);
    game.asset(STAMP, &stamp);
    game.asset(DEFAULT_SCENE, &scene);
    let exe_dir = game.packed(&[(STAMP, stamp.as_slice()), (DEFAULT_SCENE, scene.as_slice())]);

    for (kind, dir) in [("loose", game.path()), ("packed", exe_dir.as_path())] {
        let mut engine = runtime_engine(dir, opening(DEFAULT_SCENE));
        frames_until(
            &mut engine,
            &format!("the {kind} scene's imprint did not land"),
            |engine| names(engine) == ["Crate"],
        );
    }
}

/// A behaviour laying the stamp `egg` in the world every few frames.
const NEST: &str = "behavior Nest {
    Stamp? egg;
    int ticks = 0;
    void Update(float dt) {
        ticks += 1;
        if (ticks % 5 == 1) { Spawn(egg, at: Vec3(1.0, 0.0, 0.0)); }
    }
}";

/// The names the imprints of the running world bear, each once, and how many imprints there are.
fn imprint_names<A: EngineApp>(engine: &mut EngineCore<A>) -> (Vec<String>, usize) {
    use crate::khora_data::ecs::Imprint;

    let world = engine.game_world_mut().expect("bootstrapped");
    let mut names: Vec<String> = world
        .query::<(&Imprint, &Name)>()
        .map(|(_, name)| name.as_str().to_owned())
        .collect();
    let count = names.len();
    names.sort();
    names.dedup();
    (names, count)
}

/// **A script's spawns and a scene lay one revision of a stamp**, whatever its
/// file became in between. Announced, the edit reaches all of them in one frame.
#[test]
fn a_script_and_a_scene_lay_one_revision_of_a_stamp_whose_file_changed() {
    use crate::khora_core::asset::{kinds, NamedAsset};
    use crate::khora_core::script::ScriptAsset;
    use crate::khora_data::scene::loading::{LoadKind, SceneSource};
    use crate::khora_data::scene::StampLibrary;

    const STAMP: &str = "stamps/crate.kstamp";
    let stamp = AssetUUID::new_v5(STAMP);
    let game = GameDir::new("one-stamp-revision");
    game.asset(STAMP, &stamp_bytes("Crate"));
    game.asset("scripts/nest.erg", NEST.as_bytes());
    let egg = ScriptValue::Asset(ScriptAsset::new(NamedAsset::asset(stamp, kinds::STAMP)));
    let scripts = game.path().join("assets").join("scripts");
    game.asset(
        DEFAULT_SCENE,
        &scene_running(&scripts, "Nest", &[("egg", egg)]),
    );
    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    frames_until(&mut engine, "the script spawned no crate", |engine| {
        imprint_names(engine) == (vec!["Crate".to_owned()], 1)
    });

    game.asset(STAMP, &stamp_bytes("Crate Mk2"));
    let resources = &engine.runtime().resources;
    let library = resources.get::<StampLibrary>().expect("the stamp library");
    let library = Arc::clone(&library.0);
    let hub: Arc<SceneLoadHub> = resource(&engine, "the scene loads");
    let scene = scene_with_an_imprint(STAMP, &stamp_bytes("Crate"));
    let ticket = hub.file(
        engine
            .game_world_mut()
            .expect("bootstrapped")
            .inner_world_mut(),
        LoadKind::Add(SceneSource::Bytes(Arc::from(scene))),
        library,
    );
    let mut landed = false;
    frames_until(&mut engine, "the scene or a spawn did not land", |engine| {
        let (names, count) = imprint_names(engine);
        assert_eq!(names, ["Crate"], "two revisions of one stamp are laid");
        if let Some(outcome) = hub.take_outcome(ticket) {
            outcome.expect("the scene loads");
            landed = true;
        }
        landed && count >= 4
    });

    served(&engine)
        .lock()
        .expect("the service's lock")
        .invalidate(&stamp);
    frames_until(&mut engine, "the edit reached no imprint", |engine| {
        let (names, _) = imprint_names(engine);
        assert_eq!(names.len(), 1, "two revisions side by side: {names:?}");
        names == ["Crate Mk2"]
    });
}

/// **A game saved and loaded beside a newer stamp lays the revision the world
/// stands on**, the edit announced but not followed; then the imprints follow it.
#[test]
fn a_game_loaded_beside_a_newer_stamp_lays_the_revision_its_world_stands_on() {
    const STAMP: &str = "stamps/crate.kstamp";
    let game = GameDir::new("game-beside-a-newer-stamp");
    let scene = scene_with_an_imprint(STAMP, &stamp_bytes("Crate"));
    game.asset(STAMP, &stamp_bytes("Crate"));
    game.asset(DEFAULT_SCENE, &scene);
    let mut engine = runtime_engine(game.path(), opening(DEFAULT_SCENE));
    let one = |name: &str| (vec![name.to_owned()], 1);
    frames_until(&mut engine, "the scene did not land", |engine| {
        imprint_names(engine) == one("Crate")
    });

    game.asset(STAMP, &stamp_bytes("Crate Mk2"));
    served(&engine)
        .lock()
        .expect("the service's lock")
        .invalidate(&AssetUUID::new_v5(STAMP));
    let level = AssetUUID::new_v5(DEFAULT_SCENE);
    let base = crate::SceneFile::from_bytes(&scene).expect("the scene reads");
    let world = engine.game_world_mut().expect("bootstrapped");
    let save = world
        .save_game(level, &base, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    world
        .load_game(&save, level, &base)
        .expect("the game loads");
    assert_eq!(imprint_names(&mut engine), one("Crate"));
    frames_until(&mut engine, "the edit was not followed", |engine| {
        imprint_names(engine) == one("Crate Mk2")
    });
}

/// The runtime app, watched: whether a ticket was in flight each time the
/// engine let its startup go.
struct Watched {
    app: DefaultRuntimeApp,
    hubs: Option<Hubs>,
    /// One entry per `startup_ready` call: whether an index, a scene load or
    /// a compile was still in flight then.
    ready: Vec<bool>,
}

impl Watched {
    fn over(app: DefaultRuntimeApp) -> Self {
        Watched {
            app,
            hubs: None,
            ready: Vec::new(),
        }
    }
}

impl PhaseProvider for Watched {}
impl EngineApp for Watched {
    fn window_config() -> WindowConfig {
        DefaultRuntimeApp::window_config()
    }
    fn new() -> Self {
        Watched::over(DefaultRuntimeApp::new())
    }
    fn setup(&mut self, world: &mut GameWorld, runtime: &Runtime) {
        self.app.setup(world, runtime);
        self.hubs = Some(Hubs::of(runtime));
    }
    fn provide(&self, runtime: &mut Runtime) {
        self.app.provide(runtime);
    }
    fn update(&mut self, world: &mut GameWorld, inputs: &[InputEvent]) {
        self.app.update(world, inputs);
    }
    fn startup_ready(&mut self) {
        let in_flight = self
            .hubs
            .as_ref()
            .is_some_and(|hubs| hubs.indexing() || hubs.loading() || hubs.compiling());
        self.ready.push(in_flight);
        self.app.startup_ready();
    }
}

/// **The runtime is ready once its scene and its scripts landed.**
///
/// A loose game with a default scene and a script: the engine lets its startup
/// go once, on the frame the last of the three — the directory's open, the
/// scene load, the compile — has landed, with the scene's entity in the world
/// and its behaviour known; never before the scene was filed, never again
/// after.
#[test]
fn the_runtime_is_ready_once_its_scene_and_scripts_landed() {
    let game = loose_game_with_a_counter("ready");
    let app = Watched::over(DefaultRuntimeApp::at(
        game.path().to_path_buf(),
        opening(DEFAULT_SCENE),
    ));
    let mut engine = engine_with(game.path(), app);
    let calls =
        |engine: &mut EngineCore<Watched>| engine.app_mut().expect("bootstrapped").ready.len();
    assert_eq!(calls(&mut engine), 0, "the bootstrap let the startup go");

    let mut landed_frame = None;
    for at in 0..MAX_FRAMES {
        frame(&mut engine);
        if calls(&mut engine) > 0 {
            landed_frame = Some(at);
            break;
        }
    }
    assert!(
        landed_frame.is_some(),
        "the startup was not let go within {MAX_FRAMES} frames"
    );

    let in_flight = engine.app_mut().expect("bootstrapped").ready[0];
    assert!(
        !in_flight,
        "the startup was let go with an index, a scene load or a compile in flight"
    );
    assert_eq!(
        readiness(&engine).progress(engine.runtime()),
        ReadinessProgress {
            landed: 3,
            waited: 3
        },
        "the startup did not wait on the directory's open, the scene and the compile, \
         or was let go before the scene was filed"
    );
    assert_eq!(
        names(&mut engine),
        [WATCHMAN],
        "the scene's entity is not in the world once the startup was let go"
    );
    assert!(
        engine
            .game_world_mut()
            .expect("bootstrapped")
            .inner_world()
            .components()
            .key_named("Counter")
            .is_some(),
        "the scripts' behaviour is not known once the startup was let go"
    );

    for _ in 0..10 {
        frame(&mut engine);
    }
    assert_eq!(
        calls(&mut engine),
        1,
        "the startup was let go more than once"
    );
}

/// **The runtime names its game from its config.**
///
/// A `runtime.json` with no game version reads `0.1.0`; one that
/// names it keeps it. The game a config runs is its `project_name` at its
/// `game_version` — and a runtime started without `runtime.json` is the default
/// config's game, not its window title at the engine's version.
#[test]
fn the_runtime_names_its_game_from_its_config() {
    let older: RuntimeConfig = serde_json::from_str(
        r#"{ "project_name": "Khora Demo", "default_scene": "scenes/default.kscene" }"#,
    )
    .expect("a runtime.json written before games had a version reads");
    assert_eq!(older.game_version, "0.1.0", "a file without a game version");

    let built: RuntimeConfig =
        serde_json::from_str(WRITTEN_BY_THE_EDITOR).expect("the editor's runtime.json reads");
    assert_eq!(built.game_version, "0.1.0", "the version Build Game writes");

    let versioned: RuntimeConfig =
        serde_json::from_str(r#"{ "project_name": "Khora Demo", "game_version": "2.3.4" }"#)
            .expect("a runtime.json naming its version reads");
    assert_eq!(
        versioned.game_version, "2.3.4",
        "the version written is kept"
    );
    assert_eq!(
        versioned.game_identity(),
        crate::GameIdentity {
            name: "Khora Demo".to_owned(),
            version: "2.3.4".to_owned(),
        }
    );

    assert_eq!(
        RuntimeConfig::defaults().game_version,
        "0.1.0",
        "a runtime without runtime.json"
    );
    assert_eq!(
        <DefaultRuntimeApp as EngineApp>::game_identity(),
        crate::GameIdentity {
            name: RuntimeConfig::defaults().project_name,
            version: "0.1.0".to_owned(),
        },
        "the runtime app's game is its config's"
    );
}

/// **A blank game version in the runtime config is the default one.**
///
/// A `runtime.json` whose `game_version` is empty or blank names no version, as
/// a project's `project.json` with a blank `version` names none: the game runs
/// at `0.1.0`, the version the editor gives that same project, never at an
/// empty one.
#[test]
fn a_blank_game_version_in_the_runtime_config_is_the_default_one() {
    for blank in ["", "   "] {
        let cfg: RuntimeConfig = serde_json::from_str(&format!(
            r#"{{ "project_name": "Khora Demo", "game_version": "{blank}" }}"#
        ))
        .expect("a runtime.json with a blank game version reads");
        assert_eq!(
            cfg.game_identity().version,
            crate::DEFAULT_GAME_VERSION,
            "the game version {blank:?}"
        );
    }
}

/// **The runtime these tests boot reads no profile from the user's home.**
///
/// The default runtime app keeps a machine profile, at a developer's path under
/// the home folder unless `KHORA_PROFILES` names another. Every test here boots
/// it through [`runtime_engine`]: it must not read, nor file, the profile of
/// whoever runs the tests. A profile of this machine running the runtime's
/// game, every family's rows learnt at 7, sits in a home folder of the test's
/// own (`USERPROFILE`, `HOME`), and `KHORA_PROFILES` is not set before the
/// boot: the boot helper files the profiles elsewhere. The runtime booted as
/// the other tests boot it plans its first round at its quotes, not at 7.
#[test]
fn the_runtime_these_tests_boot_reads_no_profile_from_the_home_folder() {
    use crate::khora_core::agent::gorna::{CostProfile, ProfileRow, StrategyId};
    use khora_io::profiles::{profile_path, save, ProfilePlace, PROFILES_VAR};
    let home = GameDir::new("profile-home");
    std::env::remove_var(PROFILES_VAR);
    std::env::set_var("USERPROFILE", home.path());
    std::env::set_var("HOME", home.path());
    std::env::set_var("KHORA_RECORD_DECISIONS", home.path().join("journal.json"));
    let machine = khora_infra::platform::machine::read_machine(None);
    let game_identity = <DefaultRuntimeApp as EngineApp>::game_identity();
    let path = profile_path(ProfilePlace::Developer, &machine, &game_identity, &|key| {
        std::env::var_os(key)
    })
    .expect("a developer's path under the home folder");
    assert!(path.starts_with(home.path()), "{path:?}");
    let rows = (khora_agents::registered_agent::registered_agents().iter())
        .flat_map(|registration| {
            [
                StrategyId::LowPower,
                StrategyId::Balanced,
                StrategyId::HighPerformance,
            ]
            .map(|row| ProfileRow {
                agent: registration.agent.name().to_owned(),
                row,
                factor: 7.0,
                spread: 0.2,
                runs: 50,
            })
        })
        .collect();
    save(
        &path,
        &CostProfile {
            engine_version: crate::ENGINE_VERSION.to_owned(),
            machine,
            game: game_identity,
            rows,
        },
    )
    .expect("a profile in the home folder");

    let game = GameDir::new("profile-game");
    let engine = runtime_engine(game.path(), opening("scenes/missing.kscene"));
    let dcc = engine.dcc().expect("the engine booted its DCC");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut first = None;
    while first.is_none() && Instant::now() < deadline {
        first = dcc.recorded_decisions().epochs.first().cloned();
        std::thread::sleep(Duration::from_millis(10));
    }
    let first = first.expect("the DCC opened its first epoch");

    let seeded = !first.corrections.is_empty()
        && (first.corrections.iter()).all(|(_, _, c)| (c.factor - 7.0).abs() < 1e-6);
    assert!(
        !seeded,
        "the profile in the home folder seeded the runtime: {:?}",
        first.corrections
    );
}

/// **The runtime these tests boot writes no quarantine to the home folder.**
///
/// The default runtime app keeps the user's files: the files its run refuses
/// are quarantined in a list under the home folder, `.khora/quarantine.ron` for
/// a developer. Every test here boots it through [`runtime_engine`]: none may
/// write the quarantine of whoever runs the tests. Once booted, the home and
/// data folders the process names (`USERPROFILE`, `HOME`, `APPDATA`,
/// `XDG_DATA_HOME`) are scratch folders of the test's own, under the system's
/// temporary folder, not the ones it started with — checked before anything is
/// refused, so a failing run writes nothing there either. The runtime then
/// refuses a file: its quarantine lies under the scratch home, and lists it.
#[test]
fn the_runtime_these_tests_boot_writes_no_quarantine_to_the_home_folder() {
    use khora_io::profiles::ProfilePlace;
    use khora_io::trust::{
        QuarantineKey, Refusals, SecurityReason, SecurityRefusal, Trust, TrustLayer,
    };
    use khora_io::user_dirs::{data_dir, home_dir, quarantine_path};

    let env = |key: &str| std::env::var_os(key);
    let real_home = home_dir(&env);
    let real_data = data_dir(&env);
    let scratch = std::env::temp_dir();

    let game = GameDir::new("quarantine-home");
    let engine = runtime_engine(game.path(), opening("scenes/missing.kscene"));

    let home = home_dir(&env).expect("the booted test names a home folder");
    assert_ne!(
        Some(&home),
        real_home.as_ref(),
        "the boot helper points the home folder away from the real one"
    );
    assert!(
        home.starts_with(&scratch),
        "the home folder is a scratch folder: {home:?}"
    );
    let data = data_dir(&env).expect("the booted test names a data folder");
    assert_ne!(
        Some(&data),
        real_data.as_ref(),
        "the boot helper points the data folder away from the real one"
    );
    assert!(
        data.starts_with(&scratch),
        "the data folder is a scratch folder: {data:?}"
    );

    let refusals: Arc<Refusals> = resource(&engine, "the run's refusals");
    let refused = game.path().join("assets").join("textures").join("lies.png");
    refusals.refuse(
        SecurityRefusal {
            path: refused.clone(),
            trust: Trust::Project,
            layer: TrustLayer::Decoder,
            reason: SecurityReason::WrongType {
                expected: "texture".to_owned(),
            },
        },
        Some(QuarantineKey::Content([9; 32])),
    );

    let store = quarantine_path(
        ProfilePlace::Developer,
        &<DefaultRuntimeApp as EngineApp>::game_identity(),
        &env,
    )
    .expect("a developer's quarantine under the home folder");
    assert!(store.starts_with(&home), "{store:?}");
    assert!(
        store.exists(),
        "the refusal is quarantined under the scratch home: {store:?}"
    );
    let kept: Vec<PathBuf> = Refusals::new(None, Some(store))
        .quarantined()
        .into_iter()
        .map(|refusal| refusal.path)
        .collect();
    assert_eq!(kept, vec![refused], "the scratch quarantine lists the file");
}
