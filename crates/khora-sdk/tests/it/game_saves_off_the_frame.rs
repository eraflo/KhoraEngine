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

//! A game saved while it runs, through the engine's frames: the save is filed
//! with the `GameWorld`, written by the `loading` family at the background, and
//! holds the frame that filed it. The engine writes what still waits when it stops.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use khora_sdk::prelude::ecs::{EntityId, Name, Transform};
use khora_sdk::prelude::math::Vec3;
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    Activation, AgentId, EngineApp, EngineCore, GameLevel, GameSave, GameSaveHub, GameSaveOutcome,
    GameWorld, InputEvent, PhaseProvider, Runtime, SaveEnd, SaveTicket, SceneFile,
    SerializationGoal, SerializationService, SerializationServiceError, WindowConfig,
};

/// The most frames a save may take to be written: seconds, since frames are ~10 ms apart.
const MAX_FRAMES: usize = 500;

/// The family that writes the saves.
const LOADING: AgentId = AgentId::new("loading");

/// A folder of its own for the saves of one test, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-sdk-game-saves-{}-{}",
            std::process::id(),
            AssetUUID::new()
        ));
        std::fs::create_dir_all(&root).expect("a temporary folder");
        Self(root)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A level of one hero standing at zero: its scene file, and the name it is known by.
#[derive(Clone)]
struct Level {
    scene: Arc<SceneFile>,
    id: AssetUUID,
}

impl Level {
    fn new() -> Self {
        let mut world = GameWorld::new();
        let hero = world.spawn((Transform::identity(), Name::new("Hero")));
        world
            .inner_world_mut()
            .mark_authored(hero)
            .expect("a level's entities are authored");
        let scene = SerializationService::new()
            .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
            .expect("the level saves");
        Self {
            scene: Arc::new(scene),
            id: AssetUUID::new_v5("levels/one.kscene"),
        }
    }

    /// Returns this level as a game's own.
    fn as_the_games(&self) -> GameLevel {
        GameLevel {
            id: self.id,
            file: Arc::clone(&self.scene),
        }
    }

    /// Lays this level in `world`.
    fn open_in(&self, world: &mut GameWorld) {
        SerializationService::new()
            .replace_world(&self.scene, world.inner_world_mut())
            .expect("the level opens");
    }

    /// Returns the save to `path` of a game played on this level.
    fn save_to(&self, path: PathBuf) -> GameSave {
        GameSave {
            path,
            level: Some(self.as_the_games()),
            goal: SerializationGoal::EditorInterchange,
        }
    }

    /// Returns the bytes `save_game` gives of `world`.
    fn saved_at_once(&self, world: &mut GameWorld) -> Vec<u8> {
        world
            .save_game(self.id, &self.scene, SerializationGoal::EditorInterchange)
            .expect("the game saves")
            .to_bytes()
    }

    /// Returns the game the file at `path` holds, loaded by `load_game`.
    fn loaded(&self, path: &Path) -> GameWorld {
        let mut world = GameWorld::new();
        world
            .load_game(&on_disk(path), self.id, &self.scene)
            .expect("the save loads");
        world
    }
}

/// A game whose world changes at every frame: the hero stands at the number of
/// frames run, and drops a crumb.
struct Walker {
    level: Level,
    steps: u32,
    /// Saves the game in the update of that frame.
    save_at: Option<(u32, PathBuf)>,
    /// The save that update filed.
    filed: Option<SaveTicket>,
    /// Files a save of a world of its own when the engine stops.
    last_words: Option<(Arc<GameSaveHub>, PathBuf)>,
}

impl Walker {
    fn on(level: &Level) -> Self {
        Self {
            level: level.clone(),
            steps: 0,
            save_at: None,
            filed: None,
            last_words: None,
        }
    }
}

impl PhaseProvider for Walker {}
impl EngineApp for Walker {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Self::on(&Level::new())
    }
    fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
        self.level.open_in(world);
    }
    fn update(&mut self, world: &mut GameWorld, _inputs: &[InputEvent]) {
        self.steps += 1;
        walk(world, self.steps);
        if let Some((_, path)) = self.save_at.take_if(|(step, _)| *step == self.steps) {
            self.filed = Some(world.file_save_game(self.level.save_to(path)));
        }
    }
    fn on_shutdown(&mut self) {
        let Some((hub, path)) = self.last_words.take() else {
            return;
        };
        let mut world = GameWorld::new();
        world.set_game_saves(hub);
        self.level.open_in(&mut world);
        walk(&mut world, 77);
        self.filed = Some(world.file_save_game(self.level.save_to(path)));
    }
}

/// Moves the hero of `world` to `step`, and drops a crumb there.
fn walk(world: &mut GameWorld, step: u32) {
    let at = Vec3::new(step as f32, 0.0, 0.0);
    let hero = named(world, "Hero")[0];
    world.update_transform(hero, |t| t.translation = at);
    world.spawn((Transform::from_translation(at), Name::new("Crumb")));
}

/// Returns the entities of `world` called `name`.
fn named(world: &GameWorld, name: &str) -> Vec<EntityId> {
    world
        .iter_entities()
        .filter(|entity| {
            world
                .get_component::<Name>(*entity)
                .is_some_and(|n| n.as_str() == name)
        })
        .collect()
}

/// Returns where the hero of `world` stands, and how many crumbs lie there.
fn walked(world: &GameWorld) -> (f32, usize) {
    let hero = named(world, "Hero")[0];
    let at = world.get_transform(hero).expect("placed").translation.x;
    (at, named(world, "Crumb").len())
}

/// Returns the scene file at `path`.
fn on_disk(path: &Path) -> SceneFile {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    SceneFile::from_bytes(&bytes).expect("the save parses")
}

/// Asserts `outcome` is a save written whole, nothing left out.
fn assert_written(outcome: Option<GameSaveOutcome>) {
    match outcome {
        Some(Ok(SaveEnd::Written(left_out))) => assert!(left_out.is_empty(), "{left_out:?}"),
        other => panic!("the save was not written: {other:?}"),
    }
}

/// Boots an engine running `game`.
fn running(game: Walker) -> EngineCore<Walker> {
    let mut engine = EngineCore::<Walker>::new();
    engine.bootstrap(game, Runtime::new());
    engine
}

/// Runs one frame in the order a game's loop runs it.
fn frame(engine: &mut EngineCore<Walker>) {
    let runtime = Arc::clone(engine.runtime());
    let inputs = engine.drain_inputs();
    engine.run_app_update(&inputs);
    let presents = engine.begin_render_frame(&runtime);
    engine.run_scheduler(&runtime);
    engine.end_render_frame(presents);
    engine.run_maintenance();
    engine.close_frame();
    std::thread::sleep(Duration::from_millis(10));
}

/// Returns the engine's own world.
fn world(engine: &mut EngineCore<Walker>) -> &mut GameWorld {
    engine
        .game_world_mut()
        .expect("a booted engine runs a world")
}

/// Runs frames until the save filed as `ticket` has an outcome, and returns it.
fn frames_until_written(engine: &mut EngineCore<Walker>, ticket: SaveTicket) -> GameSaveOutcome {
    for _ in 0..MAX_FRAMES {
        frame(engine);
        if let Some(outcome) = world(engine).take_save_outcome(ticket) {
            return outcome;
        }
    }
    panic!("the save has no outcome within {MAX_FRAMES} frames");
}

/// Returns the engine's game save hub.
fn hub(engine: &EngineCore<Walker>) -> Arc<GameSaveHub> {
    let hub = engine.runtime().resources.get::<Arc<GameSaveHub>>();
    hub.cloned().expect("the engine installs the hub at boot")
}

/// Returns the ticket of the save the app filed.
fn filed_by_the_app(engine: &mut EngineCore<Walker>) -> SaveTicket {
    let app = engine.app_mut().expect("bootstrapped");
    app.filed.expect("the app filed a save")
}

/// The engine's world files its saves with the engine's hub.
#[test]
fn the_engine_sets_its_game_save_hub_on_its_world() {
    let folder = Folder::new();
    let level = Level::new();
    let mut engine = running(Walker::on(&level));
    let hub = hub(&engine);

    let ticket = world(&mut engine).file_save_game(level.save_to(folder.path("slot.sav")));

    assert!(hub.is_pending(ticket), "it is filed with another hub");
    assert!(world(&mut engine).take_save_outcome(ticket).is_none());
    assert_written(Some(frames_until_written(&mut engine, ticket)));
    assert!(!hub.is_pending(ticket));
}

/// Filed in the game's update, a save holds that frame, while the frames after it go on
/// moving the hero and dropping crumbs.
#[test]
fn a_save_filed_while_the_game_runs_holds_that_frame() {
    const SAVED_AT: u32 = 5;
    let folder = Folder::new();
    let level = Level::new();
    let path = folder.path("slot.sav");
    let mut game = Walker::on(&level);
    game.save_at = Some((SAVED_AT, path.clone()));
    let mut engine = running(game);
    for _ in 0..SAVED_AT {
        frame(&mut engine);
    }
    let ticket = filed_by_the_app(&mut engine);

    // It may already be written at the end of the frame that filed it.
    let outcome = world(&mut engine)
        .take_save_outcome(ticket)
        .unwrap_or_else(|| frames_until_written(&mut engine, ticket));
    assert_written(Some(outcome));
    frame(&mut engine);

    let steps = engine.app_mut().expect("bootstrapped").steps;
    assert!(steps > SAVED_AT, "the game stopped");
    assert_eq!(
        walked(world(&mut engine)),
        (steps as f32, steps as usize),
        "the game does not go on as if nothing was saved"
    );
    assert_eq!(
        walked(&level.loaded(&path)),
        (SAVED_AT as f32, SAVED_AT as usize),
        "the file holds another frame"
    );
}

/// The file written off the frame is the one `save_game` gives of the world as filed, and
/// loads through `load_game` and `file_load_game` alike.
#[test]
fn a_save_filed_between_frames_is_the_file_save_game_gives() {
    let folder = Folder::new();
    let level = Level::new();
    let path = folder.path("slot.sav");
    let mut engine = running(Walker::on(&level));
    for _ in 0..3 {
        frame(&mut engine);
    }
    let expected = level.saved_at_once(world(&mut engine));

    let ticket = world(&mut engine).file_save_game(level.save_to(path.clone()));
    assert_written(Some(frames_until_written(&mut engine, ticket)));

    let bytes = std::fs::read(&path).expect("the save is written");
    assert!(bytes == expected, "another file than `save_game` gives");
    assert_eq!(walked(&level.loaded(&path)), (3.0, 3));
    let mut filed = GameWorld::new();
    let load = filed.file_load_game(&on_disk(&path), Some(level.as_the_games()));
    let report = filed.take_load_outcome(load).expect("loaded at once");
    assert!(report.expect("the save loads").is_clean());
    assert_eq!(walked(&filed), (3.0, 3));
}

/// A save filed in the last frame's update, or after it, is written before the engine is stopped.
#[test]
fn a_save_filed_before_quitting_is_written() {
    let folder = Folder::new();
    let level = Level::new();
    let (in_update, after) = (folder.path("update.sav"), folder.path("after.sav"));
    let mut game = Walker::on(&level);
    game.save_at = Some((2, in_update.clone()));
    let mut engine = running(game);
    let hub = hub(&engine);
    frame(&mut engine);
    frame(&mut engine);
    let tickets = [
        filed_by_the_app(&mut engine),
        world(&mut engine).file_save_game(level.save_to(after.clone())),
    ];

    engine.shutdown();

    for (ticket, path) in tickets.into_iter().zip([in_update, after]) {
        assert!(!hub.is_pending(ticket), "{} still waits", path.display());
        assert_written(hub.take_outcome(ticket));
        assert_eq!(walked(&level.loaded(&path)), (2.0, 2), "{}", path.display());
    }
}

/// While the family that writes them is off, the saves wait; the engine writes them, each
/// its own moment, when it stops.
#[test]
fn a_save_filed_while_the_loading_is_off_is_written_when_the_engine_stops() {
    let folder = Folder::new();
    let level = Level::new();
    let paths = [folder.path("one.sav"), folder.path("two.sav")];
    let mut engine = running(Walker::on(&level));
    let hub = hub(&engine);
    let activation = engine.runtime().resources.get::<Arc<Activation>>();
    let activation = Arc::clone(activation.expect("the engine installs it at boot"));
    activation.deactivate(LOADING).expect("a known family");
    frame(&mut engine);
    let mut tickets = Vec::new();
    for path in &paths {
        tickets.push(world(&mut engine).file_save_game(level.save_to(path.clone())));
        frame(&mut engine);
    }
    for _ in 0..5 {
        frame(&mut engine);
    }
    assert!(tickets.iter().all(|ticket| hub.is_pending(*ticket)));

    engine.shutdown();

    for (n, (ticket, path)) in tickets.into_iter().zip(&paths).enumerate() {
        assert_written(hub.take_outcome(ticket));
        assert_eq!(walked(&level.loaded(path)), (n as f32 + 1.0, n + 1));
    }
}

/// A save the app files in its `on_shutdown` is written too: the engine writes what waits after it.
#[test]
fn a_save_filed_in_on_shutdown_is_written() {
    let folder = Folder::new();
    let level = Level::new();
    let path = folder.path("last.sav");
    let mut engine = running(Walker::on(&level));
    let hub = hub(&engine);
    frame(&mut engine);
    let app = engine.app_mut().expect("bootstrapped");
    app.last_words = Some((Arc::clone(&hub), path.clone()));

    engine.shutdown();

    let ticket = filed_by_the_app(&mut engine);
    assert!(!hub.is_pending(ticket), "it still waits");
    assert_written(hub.take_outcome(ticket));
    assert_eq!(walked(&level.loaded(&path)), (77.0, 1));
}

/// A world no engine runs writes each save before it returns, its outcome kept for its ticket.
#[test]
fn a_world_no_engine_runs_saves_at_once() {
    let folder = Folder::new();
    let level = Level::new();
    let path = folder.path("slot.sav");
    let mut world = GameWorld::new();
    level.open_in(&mut world);
    let mut tickets = Vec::new();
    for step in 1..=2 {
        walk(&mut world, step);
        let expected = level.saved_at_once(&mut world);

        tickets.push(world.file_save_game(level.save_to(path.clone())));

        let bytes = std::fs::read(&path).expect("written at once");
        assert!(bytes == expected, "another file than `save_game` gives");
    }
    // The save's own file stands where a folder is needed.
    let refused = world.file_save_game(level.save_to(path.join("slot.sav")));

    let outcome = world.take_save_outcome(refused);
    assert!(
        matches!(
            outcome,
            Some(Err(SerializationServiceError::NotWritten { .. }))
        ),
        "{outcome:?}"
    );
    assert!(tickets[0] != tickets[1] && !tickets.contains(&refused));
    for ticket in tickets {
        assert_written(world.take_save_outcome(ticket));
        assert!(world.take_save_outcome(ticket).is_none(), "taken twice");
    }
    assert_eq!(walked(&level.loaded(&path)), (2.0, 2));
}
