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

//! **Going back to a checkpoint equals loading a save taken when it was laid.**
//! One game with scripts, physics and sounds running goes back; another loads
//! the save. The first holds what the save does, and both end the same.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_core::asset::AssetHandle;
use khora_core::physics::PhysicsProvider;
use khora_core::sync::{LockExt, RwLockExt};
use khora_data::assets::SoundData;
use khora_data::ecs::{AssetRef, AudioSource, Collider, PlaybackState, RigidBody};
use khora_data::scene::{read_save_file, SaveRecord};
use khora_data::AssetStore;
use khora_sdk::prelude::ecs::{EntityId, GlobalTransform, Name, Transform};
use khora_sdk::prelude::math::Vec3;
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    EngineApp, EngineCore, GameWorld, InputEvent, PhaseProvider, Runtime, SceneFile,
    SerializationGoal, SerializationService, WindowConfig,
};

/// The most frames anything here may take: frames are ~10 ms apart, so this is seconds.
const MAX_FRAMES: usize = 600;

/// How many frames of sound the one-shot holds.
const SOUND_FRAMES: usize = 60_000;

/// A guard that starts an attack as it spawns, and says what its hooks did.
const GUARD: &str = "behavior Guard {
    int spawned = 0;
    int loaded = 0;
    int fired = 0;
    void OnSpawn() { spawned += 1; Attack(); }
    void OnLoad() { loaded += 1; }
    async void Attack() { await 0.8s; fired += 1; }
}";

/// The scripts of a project, removed when dropped.
struct Scripts(PathBuf);

impl Scripts {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-sdk-checkpoints-{}-{}",
            std::process::id(),
            AssetUUID::new()
        ));
        std::fs::create_dir_all(root.join("scripts")).expect("a scripts folder");
        std::fs::write(root.join("scripts/guard.erg"), GUARD).expect("the script is written");
        Self(root)
    }
}

impl Drop for Scripts {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A game that saves in its update when asked, before anything of that frame moves.
#[derive(Default)]
struct Game {
    level: Option<Level>,
    saves: bool,
    saved: Option<SceneFile>,
}

/// The level's scene, and the name it is known by.
#[derive(Clone)]
struct Level {
    scene: Arc<SceneFile>,
    id: AssetUUID,
}

impl Level {
    fn save(&self, world: &GameWorld) -> SceneFile {
        world
            .save_game(self.id, &self.scene, SerializationGoal::EditorInterchange)
            .expect("the game saves")
    }
}

impl PhaseProvider for Game {}
impl EngineApp for Game {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Self::default()
    }
    fn setup(&mut self, world: &mut GameWorld, runtime: &Runtime) {
        let sound = SoundData {
            samples: vec![0.01; SOUND_FRAMES],
            channels: 1,
            sample_rate: 48_000,
        };
        let store = runtime.resources.get::<AssetStore>().expect("at boot");
        let sounds = store.store::<SoundData>();
        sounds
            .write_recovered()
            .insert(blip(), AssetHandle::new(sound));
        self.level = Some(fill(world));
    }
    fn update(&mut self, world: &mut GameWorld, _inputs: &[InputEvent]) {
        if std::mem::take(&mut self.saves) {
            self.saved = self.level.as_ref().map(|level| level.save(world));
        }
    }
}

/// The sound of the level.
fn blip() -> AssetUUID {
    AssetUUID::new_v5("sounds/blip.wav")
}

/// Fills `world` with the level: a ground, a crate thrown above it, a guard and a sound.
fn fill(world: &mut GameWorld) -> Level {
    let placed = |x: f32, y: f32| {
        let at = Transform::from_translation(Vec3::new(x, y, 0.0));
        (at, GlobalTransform::new(at.to_mat4()))
    };
    let (at, drawn) = placed(0.0, -0.5);
    let slab = Collider::new_box(Vec3::new(40.0, 0.5, 40.0));
    world.spawn((
        at,
        drawn,
        RigidBody::new_static(),
        slab,
        Name::new("Ground"),
    ));
    let mut body = RigidBody::new_dynamic(8.0);
    body.initial_velocity = Vec3::new(1.5, 0.0, 0.0);
    let (at, drawn) = placed(0.0, 3.0);
    world.spawn((at, drawn, body, crate_collider(), Name::new("Crate")));
    let guard = world.spawn((Transform::identity(), Name::new("Guard")));
    world
        .add_declared_component(guard, "Guard", &[])
        .expect("the mounted scripts declare Guard");
    let (at, drawn) = placed(1.0, 0.0);
    let source = AudioSource::new(AssetRef::Asset(blip()));
    world.spawn((at, drawn, source, Name::new("Speaker")));

    let entities: Vec<EntityId> = world.iter_entities().collect();
    for entity in entities {
        let authored = world.inner_world_mut().mark_authored(entity);
        authored.expect("a level's entities are authored");
    }
    let scene = SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the level saves");
    Level {
        scene: Arc::new(scene),
        id: AssetUUID::new_v5("levels/one.kscene"),
    }
}

fn crate_collider() -> Collider {
    Collider::new_box(Vec3::new(0.3, 0.3, 0.3))
}

/// Boots an engine on the level, its scripts mounted from `scripts`.
fn running(scripts: &Scripts) -> EngineCore<Game> {
    let mut runtime = Runtime::new();
    khora_sdk::scripts::install(&mut runtime);
    khora_sdk::scripts::mount(&runtime, &scripts.0);
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(Game::default(), runtime);
    engine
}

fn world(engine: &mut EngineCore<Game>) -> &mut GameWorld {
    engine
        .game_world_mut()
        .expect("a booted engine runs a world")
}

/// Runs frames until `done` holds of the world, or panics naming `what`.
fn frames_until(
    engine: &mut EngineCore<Game>,
    what: &str,
    mut done: impl FnMut(&mut GameWorld) -> bool,
) {
    for _ in 0..MAX_FRAMES {
        engine.tick();
        std::thread::sleep(Duration::from_millis(10));
        if done(world(engine)) {
            return;
        }
    }
    panic!("not within {MAX_FRAMES} frames: {what}");
}

/// Returns the save the game takes in the update of the next frame.
fn saved_in_the_next_update(engine: &mut EngineCore<Game>) -> SaveRecord {
    engine.app_mut().expect("bootstrapped").saves = true;
    engine.tick();
    let saved = engine.app_mut().expect("bootstrapped").saved.take();
    read_save_file(&saved.expect("the game saved")).expect("the save reads")
}

fn named(world: &GameWorld, name: &str) -> EntityId {
    let is_named = |entity: &EntityId| {
        let known = world.get_component::<Name>(*entity);
        known.is_some_and(|known| known.as_str() == name)
    };
    let found = world.iter_entities().find(is_named);
    found.unwrap_or_else(|| panic!("nothing is called {name}"))
}

/// Returns the field `name` of the guard.
fn guard(world: &GameWorld, name: &str) -> Option<i64> {
    let guard = named(world, "Guard");
    let world = world.inner_world();
    let row = world.declared_row(guard, world.components().key_named("Guard")?)?;
    row.into_iter()
        .find_map(|(field, value)| (field == name).then(|| value.as_int()))?
}

fn playback(world: &GameWorld) -> Option<PlaybackState> {
    let speaker = named(world, "Speaker");
    world.get_component::<PlaybackState>(speaker).cloned()
}

fn crate_at(world: &GameWorld) -> Vec3 {
    let drawn = world.get_component::<GlobalTransform>(named(world, "Crate"));
    drawn.expect("the crate is drawn").0.translation()
}

/// What a game comes to once all that was under way has ended.
#[derive(Debug, PartialEq)]
struct End {
    names: Vec<String>,
    /// `spawned`, `loaded` and `fired`.
    guard: [Option<i64>; 3],
    playback: Option<PlaybackState>,
    /// The bodies the provider holds, and its colliders.
    provider: (usize, usize),
}

/// Plays on until the attack landed, the sound ended and the crate lies still; returns
/// what it came to, and where the crate lies.
fn played_out(engine: &mut EngineCore<Game>) -> (End, Vec3) {
    let mut still = (Vec3::ZERO, 0);
    frames_until(engine, "the game settles", |world| {
        let at = crate_at(world);
        let rests = (at - still.0).length() < 1e-4;
        still = (at, if rests { still.1 + 1 } else { 0 });
        let silent = playback(world).is_some_and(|state| state.ended);
        silent && guard(world, "fired") == Some(1) && still.1 > 30
    });
    let provider = engine
        .runtime()
        .look_up::<Arc<Mutex<Box<dyn PhysicsProvider>>>>()
        .cloned()
        .expect("the engine's own provider");
    let provider = provider.lock_recovered();
    let held = (
        provider.get_all_bodies().len(),
        provider.get_all_colliders().len(),
    );
    drop(provider);
    let world = world(engine);
    let entities = world.iter_entities();
    let mut names: Vec<String> = entities
        .filter_map(|entity| world.get_component::<Name>(entity))
        .map(|name| name.as_str().to_owned())
        .collect();
    names.sort();
    let end = End {
        names,
        guard: ["spawned", "loaded", "fired"].map(|field| guard(world, field)),
        playback: playback(world),
        provider: held,
    };
    (end, crate_at(world))
}

/// Does to the world what a game may between a checkpoint and the return.
fn play_havoc(engine: &mut EngineCore<Game>) {
    let world = world(engine);
    let speaker = named(world, "Speaker");
    world.despawn(speaker);
    let crate_id = named(world, "Crate");
    let thrown = RigidBody {
        initial_velocity: Vec3::new(0.0, 4.0, 9.0),
        ..RigidBody::new_dynamic(2.0)
    };
    *world
        .get_component_mut::<RigidBody>(crate_id)
        .expect("a body") = thrown;
    let at = Transform::from_translation(Vec3::new(1.0, 1.0, 0.5));
    let drawn = GlobalTransform::new(at.to_mat4());
    let since = (at, drawn, RigidBody::new_dynamic(8.0), crate_collider());
    let since = world.spawn(since);
    world.add_component(since, Name::new("Made since"));
    let guard = world.spawn((Transform::identity(), Name::new("Another guard")));
    world
        .add_declared_component(guard, "Guard", &[])
        .expect("declared");
    let source = AudioSource::new(AssetRef::Asset(blip()));
    world.spawn((at, drawn, source, Name::new("Another speaker")));
}

/// **Dropping a sheet equals loading what is below it**: through the engine's frames,
/// all that was under way when it was laid is under way again, and ends as it does in a
/// game loaded from a save of that moment.
#[test]
fn dropping_a_sheet_equals_loading_what_is_below() {
    let scripts = Scripts::new();
    let mut engine = running(&scripts);
    frames_until(&mut engine, "all is under way", |world| {
        let heard = playback(world).is_some_and(|state| state.cursor > 0.0);
        heard && guard(world, "spawned") == Some(1) && crate_at(world).y < 2.8
    });
    let level = engine.app_mut().and_then(|game| game.level.clone());
    let level = level.expect("setup made the level");
    let save = level.save(world(&mut engine));
    world(&mut engine).lay_checkpoint().expect("room");
    let below = read_save_file(&save).expect("the save reads");
    assert_eq!(guard(world(&mut engine), "fired"), Some(0), "premise");

    play_havoc(&mut engine);
    frames_until(&mut engine, "the attack lands", |world| {
        guard(world, "fired") == Some(1)
    });
    assert!(world(&mut engine).return_to_checkpoint());
    assert_eq!(saved_in_the_next_update(&mut engine), below);
    assert!(world(&mut engine).keep_checkpoint(), "dropped");
    let (dropped, lies) = played_out(&mut engine);

    let mut loading = running(&scripts);
    let report = world(&mut loading).load_game(&save, level.id, &level.scene);
    report.expect("the save loads");
    let (loaded, lies_there) = played_out(&mut loading);

    assert_eq!(dropped, loaded);
    assert_eq!(dropped.guard, [Some(1), Some(1), Some(1)]);
    assert_eq!(dropped.provider, (2, 2), "the ground and the crate");
    let apart = (lies - lies_there).length();
    assert!(apart < 0.05, "{apart} m apart: {lies:?}, {lies_there:?}");
}
