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

//! A game opening, leaving and coming back to levels: through the engine's frames, and in a
//! world no engine runs, where all is done at the call.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_sdk::khora_core::ecs::PersistentId;
use khora_sdk::khora_data::scene::loading::LoadTicket;
use khora_sdk::prelude::ecs::{EntityId, Name, Transform, Traveller, ZoneId};
use khora_sdk::prelude::math::Vec3;
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    AssetIdRegistry, AssetService, EngineApp, EngineCore, GameWorld, InputEvent, LevelSource,
    MetricsRegistry, PhaseProvider, Runtime, SerializationGoal, SerializationService, WindowConfig,
    ZoneRefused, ZoneStage,
};

/// The most frames an opening may take to land, about 10 ms apart: a bound, never reached.
const MAX_FRAMES: usize = 500;

pub(super) const WOOD: &str = "levels/wood.kscene";
pub(super) const TOWN: &str = "levels/town.kscene";

/// Every level is the same: a tree at 1, a player at 5 with a bag.
struct Levels;

impl LevelSource for Levels {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        if [WOOD, TOWN].map(AssetUUID::new_v5).contains(&id) {
            return Ok(level_file());
        }
        Err(format!("nobody wrote the level {id}"))
    }
}

/// Returns the file of a level: a tree at 1, a player at 5 with a bag.
pub(super) fn level_file() -> Vec<u8> {
    let mut world = GameWorld::new();
    let tree = stand(&mut world, "Tree", 1.0);
    let player = stand(&mut world, "Player", 5.0);
    let bag = stand(&mut world, "Bag", 0.5);
    world.set_parent(bag, Some(player));
    let name = "player".to_owned();
    world.add_component(player, Traveller { name });
    let inner = world.inner_world_mut();
    for (entity, id) in [(tree, 1), (player, 2), (bag, 3)] {
        inner.set_persistent_id(entity, PersistentId::authored(id));
    }
    SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the level saves")
        .to_bytes()
}

pub(super) fn stand(world: &mut GameWorld, name: &str, x: f32) -> EntityId {
    let place = Transform::from_translation(Vec3::new(x, 0.0, 0.0));
    world.spawn((place, Name::new(name)))
}

pub(super) fn level(path: &str) -> AssetUUID {
    AssetUUID::new_v5(path)
}

pub(super) fn zone(path: &str) -> ZoneId {
    ZoneId::of_level(level(path))
}

/// Returns the one entity of `world` called `name`.
#[track_caller]
pub(super) fn the(world: &GameWorld, name: &str) -> EntityId {
    let is_named = |entity: &EntityId| {
        let known = world.get_component::<Name>(*entity);
        known.is_some_and(|known| known.as_str() == name)
    };
    let found: Vec<EntityId> = world.iter_entities().filter(is_named).collect();
    let [one] = found[..] else {
        panic!("{} entities are called `{name}`, not one", found.len());
    };
    one
}

pub(super) fn x(world: &GameWorld, entity: EntityId) -> f32 {
    let place = world.get_transform(entity).expect("placed");
    place.translation.x
}

/// Returns each zone of `world` that is there, with its stage.
pub(super) fn stages(world: &GameWorld) -> Vec<(ZoneId, ZoneStage)> {
    let states = world.zones().into_iter();
    states.map(|state| (state.zone, state.stage)).collect()
}

/// A world no engine runs, whose levels are read from memory.
pub(super) fn alone() -> GameWorld {
    let mut world = GameWorld::new();
    world.set_levels(Arc::new(Levels));
    world
}

/// Opens the level at `path` in a world no engine runs.
#[track_caller]
pub(super) fn open(world: &mut GameWorld, path: &str) {
    let ticket = world.open_zone(level(path)).expect("it is not open");
    let outcome = world.take_load_outcome(ticket).expect("done at the call");
    outcome.expect("the level reads");
}

/// **A world no engine runs opens and closes zones at the call**, keeping what was done in
/// them, the player going along.
#[test]
fn a_world_no_engine_runs_opens_and_closes_at_the_call() {
    let mut world = alone();
    assert!(world.zones().is_empty());
    open(&mut world, WOOD);
    let [tree, player, bag] = ["Tree", "Player", "Bag"].map(|name| the(&world, name));
    assert_eq!(stages(&world), [(zone(WOOD), ZoneStage::Open)]);
    assert_eq!(world.active_zone(), Some(zone(WOOD)));
    assert_eq!(world.zone_of(tree), Some(zone(WOOD)));
    assert_eq!([player, bag].map(|one| world.zone_of(one)), [None; 2]);
    world.update_transform(tree, |place| place.translation.x = 10.0);

    assert!(world.close_zone(zone(WOOD)));

    assert_eq!(world.iter_entities().count(), 2);
    let left = ZoneStage::Closed { problem: None };
    assert_eq!(stages(&world), [(zone(WOOD), left)]);
    assert_eq!(world.active_zone(), None);
    assert!(!world.close_zone(zone(WOOD)), "it is closed already");
    open(&mut world, TOWN);
    assert_eq!(x(&world, the(&world, "Tree")), 1.0, "the town's own");
    assert!(world.close_zone(zone(TOWN)));
    open(&mut world, WOOD);
    assert_eq!(x(&world, the(&world, "Tree")), 10.0);
    assert_eq!(
        ["Player", "Bag"].map(|name| the(&world, name)),
        [player, bag]
    );
}

/// **One level opens under several names**, and a name open is refused.
#[test]
fn a_level_opens_under_a_name_of_the_games() {
    let mut world = alone();
    let names = ["first", "second"].map(ZoneId::named);
    for name in names {
        let opened = world.open_zone_as(name, level(WOOD));
        assert!(opened.is_ok(), "{opened:?}");
    }

    let mut expected = names.map(|name| (name, ZoneStage::Open));
    expected.sort_by_key(|(name, _)| *name);
    assert_eq!(stages(&world), expected);
    let refused = world.open_zone_as(names[0], level(WOOD));
    assert_eq!(refused, Err(ZoneRefused::AlreadyOpen { zone: names[0] }));
    assert!(world.close_zone(names[0]));
    let refused = world.open_zone_as(names[0], level(TOWN));
    let kept = level(WOOD);
    let expected = ZoneRefused::OtherLevel {
        zone: names[0],
        kept,
    };
    assert_eq!(refused, Err(expected));
}

/// **A world given no levels opens none.**
#[test]
fn a_world_without_levels_opens_no_zone() {
    let mut world = GameWorld::new();
    assert_eq!(world.open_zone(level(WOOD)), Err(ZoneRefused::NoLevels));
    assert!(world.zones().is_empty());
}

/// **A level that does not read opens nothing**, its outcome saying why.
#[test]
fn a_level_that_does_not_read_tells_why() {
    let mut world = alone();
    let ticket = world.open_zone(level("levels/lost.kscene"));
    let ticket = ticket.expect("whether it reads is told later");

    let outcome = world.take_load_outcome(ticket).expect("done at the call");
    let refused = outcome.expect_err("there is none").to_string();
    assert!(refused.contains("nobody wrote the level"), "{refused}");
    assert!(world.zones().is_empty());
}

/// **A game says which zone is active, and where a thing lies**, among the zones open.
#[test]
fn a_game_chooses_the_active_zone_and_moves_things_between_zones() {
    let mut world = alone();
    open(&mut world, WOOD);
    open(&mut world, TOWN);
    assert!(world.set_active_zone(Some(zone(TOWN))));
    assert_eq!(world.active_zone(), Some(zone(TOWN)));
    let stone = stand(&mut world, "Stone", 3.0);
    assert_eq!(world.zone_of(stone), Some(zone(TOWN)));
    let nowhere = Some(ZoneId::named("nowhere"));
    assert!(!world.set_active_zone(nowhere));
    assert_eq!(world.active_zone(), Some(zone(TOWN)));
    assert!(
        !world.move_to_zone(stone, nowhere),
        "it would be lost there"
    );

    assert!(world.move_to_zone(stone, Some(zone(WOOD))));

    assert_eq!(world.zone_of(stone), Some(zone(WOOD)));
    assert!(world.close_zone(zone(TOWN)));
    assert_eq!(the(&world, "Stone"), stone);
    assert!(world.set_active_zone(None), "the game itself");
    assert!(world.move_to_zone(stone, None));
    assert!(world.close_zone(zone(WOOD)));
    assert_eq!((the(&world, "Stone"), world.zone_of(stone)), (stone, None));
    assert!(!world.set_active_zone(Some(zone(WOOD))), "it is closed");
    assert!(world.despawn(stone));
    assert!(!world.move_to_zone(stone, None), "it is dead");
}

/// **Going back to a checkpoint opens the zone again** in a world no engine runs too.
#[test]
fn going_back_at_the_call_reopens_the_zone() {
    let mut world = alone();
    open(&mut world, WOOD);
    let tree = the(&world, "Tree");
    world.lay_checkpoint().expect("none is laid");
    assert!(world.close_zone(zone(WOOD)));

    assert!(world.return_to_checkpoint());

    assert_eq!(the(&world, "Tree"), tree);
    assert_eq!(stages(&world), [(zone(WOOD), ZoneStage::Open)]);
    assert_eq!(world.active_zone(), Some(zone(WOOD)));
}

/// **What names an entity of a zone left finds it again**: asleep meanwhile, neither alive nor
/// dead.
#[test]
fn an_entity_of_a_zone_left_is_asleep_until_it_is_opened_again() {
    let mut world = alone();
    open(&mut world, WOOD);
    let [tree, player] = ["Tree", "Player"].map(|name| the(&world, name));
    let stone = stand(&mut world, "Stone", 3.0);
    assert!(world.despawn(stone));
    assert!(!world.is_asleep(tree));

    assert!(world.close_zone(zone(WOOD)));

    let asleep = [tree, player, stone].map(|one| world.is_asleep(one));
    assert_eq!(asleep, [true, false, false]);
    assert!(world.get_transform(tree).is_none());
    open(&mut world, WOOD);
    assert_eq!(the(&world, "Tree"), tree);
    assert!(!world.is_asleep(tree));
}

/// A game that does nothing by itself.
pub(super) struct Game;

impl PhaseProvider for Game {}
impl EngineApp for Game {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Game
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {}
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// A project on disk holding the wood, removed when dropped.
pub(super) struct Project(PathBuf);

impl Project {
    pub(super) fn new() -> Self {
        let name = format!("khora-sdk-zones-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let file = root.join("assets").join(WOOD);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("the folder");
        std::fs::write(file, level_file()).expect("the level is written");
        Self(root)
    }

    /// Writes `text` as what this project's studio says of old saves.
    pub(super) fn say_of_old_saves(&self, text: &str) {
        std::fs::write(self.0.join("saves.ron"), text).expect("the file is written");
    }

    /// Returns a runtime reading this project's assets.
    pub(super) fn runtime(&self) -> Runtime {
        let guard = khora_sdk::trust::FileGuard::new(
            &self.0,
            khora_sdk::trust::Trust::Project,
            khora_sdk::trust::Refusals::detached(),
        );
        let ids = AssetIdRegistry::load_or_unread(&guard);
        let metrics = Arc::new(MetricsRegistry::new());
        let assets = AssetService::open_loose_files(&self.0, &ids, metrics);
        let mut runtime = Runtime::new();
        let assets = Arc::new(Mutex::new(assets.expect("the project opens")));
        runtime.services.insert(assets);
        runtime
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn world(engine: &mut EngineCore<Game>) -> &mut GameWorld {
    engine
        .game_world_mut()
        .expect("a booted engine runs a world")
}

/// Plays frames until `ticket` landed.
#[track_caller]
pub(super) fn wait_for(engine: &mut EngineCore<Game>, ticket: LoadTicket) {
    for _ in 0..MAX_FRAMES {
        engine.tick();
        if let Some(outcome) = world(engine).take_load_outcome(ticket) {
            outcome.expect("the level reads");
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing landed within {MAX_FRAMES} frames");
}

/// **A game the engine runs opens the levels of its project**, leaves them and finds them as
/// it left them, with nothing to wire.
#[test]
fn a_game_the_engine_runs_opens_the_levels_of_its_project() {
    let project = Project::new();
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(Game, project.runtime());
    let ticket = world(&mut engine).open_zone(level(WOOD));
    let ticket = ticket.expect("it is not open");
    assert_eq!(
        stages(world(&mut engine)),
        [(zone(WOOD), ZoneStage::Opening)]
    );
    wait_for(&mut engine, ticket);
    let game = world(&mut engine);
    let player = the(game, "Player");
    let tree = the(game, "Tree");
    game.update_transform(tree, |place| place.translation.x = 10.0);

    assert!(game.close_zone(zone(WOOD)));

    // Long enough for the sheet to be written off the frame.
    for _ in 0..20 {
        engine.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
    let game = world(&mut engine);
    assert_eq!(game.iter_entities().count(), 2);
    let left = ZoneStage::Closed { problem: None };
    assert_eq!(stages(game), [(zone(WOOD), left)]);
    let ticket = game.open_zone(level(WOOD)).expect("it is closed");
    wait_for(&mut engine, ticket);
    let game = world(&mut engine);
    assert_eq!(x(game, the(game, "Tree")), 10.0);
    assert_eq!(the(game, "Player"), player);
}

/// **The engine gives back the ids no one names, by itself**, once many sleep.
#[test]
fn a_game_the_engine_runs_gives_back_the_ids_no_one_names() {
    let project = Project::new();
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(Game, project.runtime());
    let ticket = world(&mut engine).open_zone(level(WOOD));
    wait_for(&mut engine, ticket.expect("it is not open"));
    let game = world(&mut engine);
    assert_eq!(game.active_zone(), Some(zone(WOOD)));
    let crowd: Vec<EntityId> = (0..4_500).map(|_| game.spawn(())).collect();
    assert!(game.close_zone(zone(WOOD)));
    assert!(crowd.iter().all(|one| game.is_asleep(*one)));

    for _ in 0..MAX_FRAMES {
        engine.tick();
        let game = world(&mut engine);
        if crowd.iter().all(|one| !game.is_asleep(*one)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("they sleep still after {MAX_FRAMES} frames");
}
