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

//! What a game keeps outside its world, through its saves, its loads and its checkpoints.
//!
//! Their sections are registered here, not in the integration tests: every save of a binary
//! holds those it links, and there saves are compared byte for byte.

mod random_sections;
mod sections;

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::event::Channel;
use khora_core::lane::{Reserve, Staging};
use khora_core::math::Vec3;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::Runtime;
use khora_data::ecs::{Name, Transform, World};
use khora_data::register_save_section;
use khora_data::scene::loading::{
    LoadKind, LoadTicket, SceneLoadRequest, SceneLoading, SceneSource,
};
use khora_data::scene::saving::{GameLevel, GameSave, SaveTicket};
use khora_data::scene::{GameToOpen, NoLevels, NoStamps, SaveFile, SaveSection};
use serde::{Deserialize, Serialize, Serializer};

use super::ZoneState;
use crate::checkpoints::{install_checkpoints, CheckpointHub};
use crate::game_saves::{install_game_saving, GameSaveHub, SaveEnd};
use crate::levels::LevelSource;
use crate::scene_loads::{install_scene_loading, LoadOutcome, SceneLoadHub};
use crate::serialization::SerializationService;
use crate::systems::scene_intake::take_in_loads;

/// Frames enough for a load to land, and for a return filed behind it.
const SETTLE_FRAMES: usize = 4;

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// What was done of the story.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Quests {
    done: Vec<String>,
    stage: u32,
}
register_save_section!(Quests, "tests/io/quests");

impl Quests {
    /// Returns the story at `stage`.
    fn at(stage: u32) -> Self {
        let done = (1..=stage % 4).map(|n| format!("quest {n}")).collect();
        Self { done, stage }
    }
}

/// How long the game was played.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Clock {
    seconds: f64,
}
register_save_section!(Clock, "tests/io/clock");

/// Refuses to be written at 1, panics at 2.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Stubborn {
    #[serde(serialize_with = "written_when_willing")]
    mood: u8,
}
register_save_section!(Stubborn, "tests/io/stubborn");

fn written_when_willing<S: Serializer>(mood: &u8, serializer: S) -> Result<S::Ok, S::Error> {
    match mood {
        1 => Err(serde::ser::Error::custom("the ink is dry")),
        2 => panic!("the ink is spilled"),
        mood => serializer.serialize_u8(*mood),
    }
}

/// The one level there is, whatever it is asked for: a hero standing at zero.
#[derive(Clone)]
struct Level(Arc<SceneFile>);

impl Level {
    fn new() -> Self {
        let mut world = World::new();
        let hero = world.spawn((Transform::identity(), Name::new("Hero")));
        world.set_persistent_id(hero, hero_id());
        let level = SerializationService::new().save_world(&world, GOAL);
        Self(Arc::new(level.expect("the level saves")))
    }

    fn source(&self) -> SceneSource {
        SceneSource::Bytes(self.0.to_bytes().into())
    }
}

impl LevelSource for Level {
    fn level(&self, _: AssetUUID) -> Result<Vec<u8>, String> {
        Ok(self.0.to_bytes())
    }
}

/// Returns the identity of the hero of the game itself.
fn hero_id() -> PersistentId {
    PersistentId::authored(1)
}

fn level_id() -> AssetUUID {
    AssetUUID::new_v5("levels/house.kscene")
}

/// A game in its level, and a runtime wired as the engine wires the loads, the saves and the
/// checkpoints.
struct Play {
    world: World,
    runtime: Runtime,
    level: Level,
    folder: tempfile::TempDir,
}

impl Play {
    fn new() -> Self {
        Self::over(Runtime::new())
    }

    /// Returns a game played with `runtime`, what it lacks installed.
    fn over(mut runtime: Runtime) -> Self {
        runtime.resources.insert(Reserve::new());
        install_scene_loading(&mut runtime);
        install_game_saving(&mut runtime);
        install_checkpoints(&mut runtime);
        let level = Level::new();
        let mut world = World::new();
        let opened = SerializationService::new().load_world(&level.0, &mut world);
        opened.expect("the level opens");
        Self {
            world,
            runtime,
            level,
            folder: tempfile::tempdir().expect("a temporary folder"),
        }
    }

    fn resource<T: Clone + Send + Sync + 'static>(&self) -> T {
        let held = self.runtime.resources.get::<T>().cloned();
        held.unwrap_or_else(|| panic!("no {} installed", std::any::type_name::<T>()))
    }

    fn loads(&self) -> Arc<SceneLoadHub> {
        self.resource()
    }

    fn saves(&self) -> Arc<GameSaveHub> {
        self.resource()
    }

    fn checkpoints(&self) -> Arc<CheckpointHub> {
        self.resource()
    }

    /// Returns the section `T` as the runtime holds it.
    fn slot<T: SaveSection>(&self) -> Arc<RwLock<T>> {
        self.resource()
    }

    fn get<T: SaveSection>(&self) -> T {
        let slot = self.slot::<T>();
        let value = slot.read().expect("nobody panicked").clone();
        value
    }

    fn set<T: SaveSection>(&self, value: T) {
        *self.slot::<T>().write().expect("nobody panicked") = value;
    }

    /// Has the story be at `stage`, `seconds` into the game.
    fn tell(&self, stage: u32, seconds: f64) {
        self.set(Quests::at(stage));
        self.set(Clock { seconds });
    }

    /// Fails unless the story is at `stage`, `seconds` into the game.
    #[track_caller]
    fn assert_told(&self, stage: u32, seconds: f64) {
        assert_eq!(self.get::<Quests>(), Quests::at(stage));
        assert_eq!(self.get::<Clock>(), Clock { seconds });
    }

    fn hero(&self) -> EntityId {
        let hero = self.world.entity_with_id(hero_id());
        hero.expect("the hero lives")
    }

    /// Moves the hero to `x`.
    fn walk(&mut self, x: f32) {
        let (hero, place) = (self.hero(), Vec3::new(x, 0.0, 0.0));
        let place = Transform::from_translation(place);
        assert!(self.world.set_component(hero, place));
    }

    /// Returns where the hero stands.
    fn x(&self) -> f32 {
        let place = self.world.get::<Transform>(self.hero());
        place.expect("placed").translation.x
    }

    /// Returns all of the game but its sections.
    fn standing(&self) -> (f32, usize, Vec<ZoneState>) {
        let zones = self.loads().zones().states();
        (self.x(), self.world.entity_count(), zones)
    }

    /// Plays frames until what was filed is done: prepared off the frame, landed at a boundary.
    fn settle(&mut self) {
        let requests = self.resource::<Channel<SceneLoadRequest>>();
        let loading = self.resource::<Arc<dyn SceneLoading>>();
        for _ in 0..SETTLE_FRAMES {
            let mut staging = Staging::new();
            for request in requests.drain() {
                match loading.prepare_leased(request) {
                    (prepared, Some(lease)) => staging.stage_while(vec![prepared], lease),
                    (prepared, None) => staging.stage(vec![prepared]),
                }
            }
            self.resource::<Reserve>().receive(staging);
            take_in_loads(&mut self.world, &self.runtime);
        }
    }

    /// Files `kind`, and returns what came of it.
    fn file(&mut self, kind: LoadKind) -> LoadOutcome {
        let loads = self.loads();
        let ticket = loads.file(&mut self.world, kind, Arc::new(NoStamps));
        self.settle();
        loads.take_outcome(ticket).expect("it is done")
    }

    /// Returns what loads the game `save` holds.
    fn game(&self, save: &SceneFile) -> LoadKind {
        LoadKind::Game {
            save: SceneSource::Bytes(save.to_bytes().into()),
            level: Some((level_id(), self.level.source())),
            levels: Arc::new(self.level.clone()),
            without: Vec::new(),
        }
    }

    /// Loads `save`, off the frame when `is_filed`, at the call otherwise.
    fn try_load(&mut self, save: &SceneFile, is_filed: bool) -> LoadOutcome {
        if is_filed {
            let game = self.game(save);
            return self.file(game);
        }
        let level = self.level.clone();
        let own = Some((level_id(), &*level.0));
        let loads = self.loads();
        loads.load_game(
            &mut self.world,
            GameToOpen {
                save,
                level: own,
                levels: &level,
                without: &[],
            },
            &NoStamps,
        )
    }

    /// Loads `save`, which adapts nothing.
    #[track_caller]
    fn load(&mut self, save: &SceneFile, is_filed: bool) {
        let read = self.try_load(save, is_filed);
        let read = read.unwrap_or_else(|error| panic!("filed: {is_filed}: {error}"));
        assert!(read.is_clean(), "{read:?}");
    }

    /// Returns the save of the game, made at the call.
    #[track_caller]
    fn saved(&mut self) -> SceneFile {
        let own = Some((level_id(), &*self.level.0));
        let loads = self.loads();
        let saved = loads.save_game(&mut self.world, own, GOAL, &NoLevels, &NoStamps);
        let (save, left_out) = saved.unwrap_or_else(|error| panic!("the game saves: {error}"));
        assert_eq!(left_out, []);
        save
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("slot.ksave")
    }

    /// Files a save of the game to [`path`](Self::path), not written yet.
    fn file_save(&mut self) -> SaveTicket {
        let level = GameLevel {
            id: level_id(),
            file: Arc::clone(&self.level.0),
        };
        let save = GameSave {
            path: self.path(),
            level: Some(level),
            goal: GOAL,
        };
        let saves = self.saves();
        saves.file(
            &mut self.world,
            save,
            Arc::new(NoLevels),
            Arc::new(NoStamps),
        )
    }

    /// Writes the save filed as `ticket`, and returns its file.
    #[track_caller]
    fn written(&self, ticket: SaveTicket) -> SceneFile {
        let saves = self.saves();
        saves.finish();
        match saves.take_outcome(ticket) {
            Some(Ok(SaveEnd::Written(left_out))) => assert_eq!(left_out, []),
            other => panic!("the game is not written: {other:?}"),
        }
        let bytes = std::fs::read(self.path()).expect("it is written");
        SceneFile::from_bytes(&bytes).expect("it parses")
    }

    fn lay(&mut self) {
        let laid = self.checkpoints().lay(&mut self.world);
        laid.expect("few are laid");
    }

    /// Goes back to the checkpoint laid last, and waits for it.
    #[track_caller]
    fn go_back(&mut self) {
        let checkpoints = self.checkpoints();
        assert!(checkpoints.go_back(&mut self.world), "one is laid");
        self.settle();
        assert!(!checkpoints.is_returning());
    }

    /// Files the opening of a zone.
    fn open_a_zone(&mut self) -> LoadTicket {
        let zone = khora_core::ecs::ZoneId::named("wood");
        let (loads, level) = (self.loads(), Arc::new(self.level.clone()));
        let stamps = Arc::new(NoStamps);
        let opened = loads.open_zone(&mut self.world, zone, level_id(), level, stamps);
        opened.expect("it is not open")
    }
}

/// Returns the save `file` with its sections as `edit` leaves them.
fn with_sections(
    file: &SceneFile,
    edit: impl FnOnce(&mut std::collections::BTreeMap<String, Vec<u8>>),
) -> SceneFile {
    let mut save = parts(file);
    edit(&mut save.sections);
    save.to_file()
}

/// Returns the parts of the save `file`.
#[track_caller]
fn parts(file: &SceneFile) -> SaveFile {
    SaveFile::read(file).unwrap_or_else(|error| panic!("the save reads: {error:?}"))
}
