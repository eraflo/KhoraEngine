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

//! An asset kind a game declares with the SDK alone, and the life of one of its assets.
//!
//! The game's part is the first half of the file: a value type, the kind, a
//! decoder and the reference an entity holds, each registered beside what it
//! registers. The engine then indexes the kind's files, decodes one something
//! names off the frame, saves the reference, and frees the value once nothing
//! names it, as it does for its own kinds.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_sdk::khora_core::asset::{kinds, Asset, AssetKind, NamedAsset, NoLocalSource, Stored};
use khora_sdk::khora_core::renderer::api::resource::CpuTexture;
use khora_sdk::khora_core::sync::{LockExt, RwLockExt};
use khora_sdk::khora_data::assets::AssetValueRegistration;
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::prelude::ecs::{EntityId, Transform};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::trust::{FileGuard, FileKind, Limits, Refusals, Trust};
use khora_sdk::{
    AssetDecoder, AssetIdRegistry, AssetService, DecoderRegistration, EngineApp, EngineCore,
    GameWorld, InputEvent, LivenessConfig, MetricsRegistry, PhaseProvider, Runtime,
    SerializationGoal, SerializationService, WindowConfig,
};

// ─── The kind, as a game declares it ────────────────────────────────────────

khora_sdk::khora_core::register_asset_kind!(
    /// The ground's relief: the project's `*.heightmap` files.
    pub const HEIGHTMAP = "heightmap", icon = Image, plural = "Heightmaps"
);

/// A grid of heights, and the texture the ground is painted with.
#[derive(Debug, Clone, PartialEq)]
pub struct Heightmap {
    /// How many heights a row holds.
    pub columns: usize,
    /// The heights in metres, row after row.
    pub heights: Vec<f32>,
    /// The texture painted over the relief.
    pub ground: AssetUUID,
}

impl Stored for Heightmap {}

impl Asset for Heightmap {
    const KIND: AssetKind = HEIGHTMAP;
    type LocalSource = NoLocalSource;

    /// A heightmap is not drawn without its ground texture.
    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.push(NamedAsset::asset(self.ground, kinds::TEXTURE));
    }
}

khora_sdk::inventory::submit!(AssetValueRegistration::of::<Heightmap>());

/// Reads the text of a `.heightmap` file.
///
/// `heightmap <columns> <rows>`, then `ground <the texture's uuid>`, then the
/// heights.
#[derive(Clone, Default)]
pub struct HeightmapDecoder;

impl AssetDecoder<Heightmap> for HeightmapDecoder {
    fn sniff(&self, head: &[u8]) -> bool {
        head.starts_with(b"heightmap ")
    }

    fn limits(&self, trust: Trust) -> Limits {
        Limits::of(FileKind::Text, trust)
    }

    fn load(&self, bytes: &[u8]) -> Result<Heightmap, Box<dyn Error + Send + Sync>> {
        let mut words = std::str::from_utf8(bytes)?.split_whitespace();
        if words.next() != Some("heightmap") {
            return Err("not a heightmap".into());
        }
        let columns: usize = words.next().ok_or("no column count")?.parse()?;
        let rows: usize = words.next().ok_or("no row count")?.parse()?;
        if words.next() != Some("ground") {
            return Err("no ground texture".into());
        }
        let ground: AssetUUID = words.next().ok_or("no ground texture")?.parse()?;
        let heights: Vec<f32> = words.map(str::parse).collect::<Result<_, _>>()?;
        if columns.checked_mul(rows) != Some(heights.len()) {
            return Err(format!("{} heights for {columns} x {rows}", heights.len()).into());
        }
        Ok(Heightmap {
            columns,
            heights,
            ground,
        })
    }
}

/// Returns the texture a `.heightmap` file names, for the project's index.
fn heightmap_dependencies(
    _path: &str,
    bytes: &[u8],
    _uuid_of: &dyn Fn(&str) -> AssetUUID,
) -> Vec<AssetUUID> {
    HeightmapDecoder
        .load(bytes)
        .map_or_else(|_| Vec::new(), |heightmap| vec![heightmap.ground])
}

khora_sdk::inventory::submit! {
    DecoderRegistration {
        kind: HEIGHTMAP,
        register: |service| {
            service.register_decoder::<Heightmap>(HEIGHTMAP.name(), HeightmapDecoder);
        },
        dependencies_of: Some(heightmap_dependencies),
    }
}

khora_sdk::khora_data::register_asset_ref!(
    Heightmap,
    domain = Render,
    default = AssetRef::<Heightmap>::Asset(AssetUUID::default()),
);

// ─── The life of one ────────────────────────────────────────────────────────

/// The project's one good heightmap.
const HILLS: &str = "terrain/hills.heightmap";

/// The texture [`HILLS`] is painted with.
const GRASS: &str = "textures/grass.png";

/// The most frames an asset may take to land or to be freed, ~10 ms apart.
const MAX_FRAMES: usize = 500;

/// How many frames an asset is watched staying as it is.
const FRAMES_WATCHED: usize = 10;

/// A PNG of one brown pixel.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\
\x00\x00\x00\x90wS\xde\x00\x00\x00\x0cIDATx\x9ccHpP\x00\x00\x01\xc4\x00\xc1\xa9\x91\xbf\x02\x00\
\x00\x00\x00IEND\xaeB`\x82";

/// A game under which an asset nothing names is freed at once, not after thirty seconds.
struct Game;

impl PhaseProvider for Game {}
impl EngineApp for Game {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Game
    }
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(LivenessConfig {
            min_dormant_runs: 0,
            max_dormant_seconds: 0.0,
            ..LivenessConfig::default()
        });
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {}
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// A project folder of its own, removed when dropped.
struct Project(PathBuf);

impl Project {
    /// Makes the project `name` holding `files`, by path under `assets/`.
    fn new(name: &str, files: &[(&str, &[u8])]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-sdk-kind-of-a-game-{name}-{}-{}",
            std::process::id(),
            AssetUUID::new()
        ));
        for (path, bytes) in files {
            let file = root.join("assets").join(path);
            std::fs::create_dir_all(file.parent().expect("a folder")).expect("the asset's folder");
            std::fs::write(file, bytes).expect("the asset's file");
        }
        Project(root)
    }

    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The engine running [`Game`] over a project's files.
struct Running {
    engine: EngineCore<Game>,
    assets: Arc<Mutex<AssetService>>,
}

impl Running {
    /// Boots the engine over `project`, its asset service in the runtime as a launcher puts it.
    fn over(project: &Project) -> Self {
        let registry = AssetIdRegistry::load_or_unread(&FileGuard::new(
            project.root(),
            Trust::Project,
            Refusals::detached(),
        ));
        let service = AssetService::open_loose_files(
            project.root(),
            &registry,
            Arc::new(MetricsRegistry::new()),
        )
        .expect("the project's files are indexed");
        let assets = Arc::new(Mutex::new(service));

        let mut runtime = Runtime::new();
        runtime.services.insert(Arc::clone(&assets));
        let mut engine = EngineCore::<Game>::new();
        engine.bootstrap(Game, runtime);
        Self { engine, assets }
    }

    fn world(&mut self) -> &mut GameWorld {
        self.engine.game_world_mut().expect("the game's world")
    }

    fn frame(&mut self) {
        self.engine.tick();
        std::thread::sleep(Duration::from_millis(10));
    }

    /// Runs frames until `done` holds; panics naming `what` when it never does.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        for _ in 0..MAX_FRAMES {
            self.frame();
            if done(self) {
                return;
            }
        }
        panic!("{what} did not happen within {MAX_FRAMES} frames");
    }

    /// Returns the value of the heightmap `uuid` in the engine's asset store, if it is there.
    fn heightmap(&mut self, uuid: AssetUUID) -> Option<Heightmap> {
        let heightmaps = self.world().assets().store::<Heightmap>();
        let held = heightmaps.read_recovered();
        held.get(&uuid).map(|heightmap| (**heightmap).clone())
    }

    /// Tells whether the engine's asset store holds the texture `uuid`.
    fn has_texture(&mut self, uuid: AssetUUID) -> bool {
        let textures = self.world().assets().store::<CpuTexture>();
        let held = textures.read_recovered();
        held.contains(&uuid)
    }
}

/// The text of a 2 x 2 heightmap painted with [`GRASS`].
fn hills() -> String {
    format!(
        "heightmap 2 2\nground {}\n0 1.5\n2 0.5\n",
        AssetUUID::new_v5(GRASS)
    )
}

/// The heightmap `entity` references in `world`, as an asset of the project.
fn referenced(world: &GameWorld, entity: EntityId) -> Option<AssetUUID> {
    match world.get_component::<AssetRef<Heightmap>>(entity)? {
        AssetRef::Asset(uuid) => Some(*uuid),
        _ => None,
    }
}

/// **A kind declared with the SDK alone lives like the engine's own.**
///
/// A heightmap an entity names lands in the asset store with the texture it
/// names, stays while it is named, is still named by a scene saved and loaded
/// back, and is freed, its texture with it, once nothing names it.
#[test]
fn a_kind_declared_with_the_sdk_alone_lives_like_the_engines_own() {
    let project = Project::new("life", &[(HILLS, hills().as_bytes()), (GRASS, PNG)]);
    let mut game = Running::over(&project);
    let (hills, grass) = (AssetUUID::new_v5(HILLS), AssetUUID::new_v5(GRASS));
    {
        let assets = game.assets.lock_recovered();
        let indexed = assets.index().get_metadata(&hills).expect("it is indexed");
        assert_eq!(indexed.kind, HEIGHTMAP, "its extension is its kind's name");
        assert_eq!(indexed.dependencies, vec![grass]);
    }

    // An entity names it: its value lands, and the texture it names.
    let ground = game
        .world()
        .spawn((Transform::identity(), AssetRef::<Heightmap>::Asset(hills)));
    game.until("the heightmap landing", |game| {
        game.heightmap(hills).is_some()
    });
    assert_eq!(
        game.heightmap(hills),
        Some(Heightmap {
            columns: 2,
            heights: vec![0.0, 1.5, 2.0, 0.5],
            ground: grass,
        })
    );
    game.until("its ground texture landing", |game| game.has_texture(grass));
    for frame in 0..FRAMES_WATCHED {
        game.frame();
        assert!(
            game.heightmap(hills).is_some() && game.has_texture(grass),
            "frame {frame}: named by the entity, both stay"
        );
    }

    // The scene keeps the reference.
    let scenes = SerializationService::new();
    let world = game.world().inner_world_mut();
    let id = world.persistent_id(ground).expect("the entity's identity");
    let (scene, left_out) = scenes
        .save_world_reporting(world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    assert!(left_out.is_empty(), "{left_out:?}");
    let mut loaded = GameWorld::new();
    let report = scenes
        .load_world(&scene, loaded.inner_world_mut())
        .expect("the scene loads");
    assert!(report.entries.is_empty(), "{:?}", report.entries);
    let ground_loaded = loaded
        .iter_entities()
        .find(|entity| loaded.inner_world().persistent_id(*entity) == Some(id))
        .expect("the entity is loaded");
    assert_eq!(referenced(&loaded, ground_loaded), Some(hills));

    // Nothing names it any more: it is freed, then the texture it named.
    assert!(game.world().despawn(ground));
    game.until("the heightmap and its texture being freed", |game| {
        game.heightmap(hills).is_none() && !game.has_texture(grass)
    });
}

/// **A file the decoder refuses leaves the store empty.**
///
/// Neither a file that does not start as a heightmap nor one short of a height
/// gives a value, and the engine goes on: a good heightmap named after them
/// lands.
#[test]
fn a_file_the_decoder_refuses_leaves_the_store_empty() {
    const RENAMED: &str = "terrain/renamed_picture.heightmap";
    const SHORT: &str = "terrain/short.heightmap";
    let hills_text = hills();
    let one_height_short = hills_text.trim_end().trim_end_matches("0.5");
    let project = Project::new(
        "refused",
        &[
            (RENAMED, PNG),
            (SHORT, one_height_short.as_bytes()),
            (HILLS, hills_text.as_bytes()),
            (GRASS, PNG),
        ],
    );
    let mut game = Running::over(&project);

    let refused = [RENAMED, SHORT].map(AssetUUID::new_v5);
    for uuid in refused {
        game.world().spawn(AssetRef::<Heightmap>::Asset(uuid));
    }
    game.until("both files being refused", |game| {
        let assets = game.assets.lock_recovered();
        refused.iter().all(|uuid| assets.has_failed(uuid))
    });

    let hills = AssetUUID::new_v5(HILLS);
    game.world().spawn(AssetRef::<Heightmap>::Asset(hills));
    game.until("the good heightmap landing", |game| {
        game.heightmap(hills).is_some()
    });
    for uuid in refused {
        assert_eq!(game.heightmap(uuid), None);
    }
}
