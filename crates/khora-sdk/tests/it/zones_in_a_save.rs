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

//! A game with zones saved and loaded by its `GameWorld`: through the engine's frames, and in a
//! world no engine runs, where all is done at the call.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use khora_sdk::prelude::ecs::{EntityId, ZoneId};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    EngineCore, GameLevel, GameSave, GameSaveOutcome, GameWorld, SaveEnd, SceneFile, SceneLoadHub,
    SerializationGoal, SerializationServiceError, ZoneStage,
};

use super::zones::{
    alone, level, level_file, open, stages, stand, the, wait_for, world, x, zone, Game, Project,
    TOWN, WOOD,
};

/// The most frames a save may take to be written: seconds, since frames are ~10 ms apart.
const MAX_FRAMES: usize = 500;

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// Returns the level of the game itself, the same as any other's.
fn house() -> (AssetUUID, SceneFile) {
    let file = SceneFile::from_bytes(&level_file()).expect("the level parses");
    (level("levels/house.kscene"), file)
}

/// Returns the entity called `name` of `zone`.
#[track_caller]
fn the_one_of(world: &GameWorld, zone: Option<ZoneId>, name: &str) -> EntityId {
    let is_it = |one: &EntityId| {
        let known = world.get_component::<khora_sdk::prelude::ecs::Name>(*one);
        known.is_some_and(|known| known.as_str() == name) && world.zone_of(*one) == zone
    };
    let found: Vec<EntityId> = world.iter_entities().filter(is_it).collect();
    let [one] = found[..] else {
        panic!("{} `{name}` in {zone:?}, not one", found.len());
    };
    one
}

/// Moves the tree of `zone` to `to`.
#[track_caller]
fn move_the_tree(world: &mut GameWorld, zone: Option<ZoneId>, to: f32) {
    let tree = the_one_of(world, zone, "Tree");
    world.update_transform(tree, |place| place.translation.x = to);
}

/// Fails unless `game` is in the wood, its tree at 10 and a stone made there, the town left.
#[track_caller]
fn assert_in_the_wood(game: &GameWorld) {
    let mut expected = [
        (zone(WOOD), ZoneStage::Open),
        (zone(TOWN), ZoneStage::Closed { problem: None }),
    ];
    expected.sort_by_key(|(zone, _)| *zone);
    assert_eq!(stages(game), expected);
    assert_eq!(game.active_zone(), Some(zone(WOOD)));
    let wood = Some(zone(WOOD));
    assert_eq!(x(game, the_one_of(game, wood, "Tree")), 10.0);
    assert_eq!(x(game, the_one_of(game, wood, "Stone")), 3.0);
    assert_eq!(game.zone_of(the(game, "Player")), None);
}

/// Plays in the town, left, then in the wood, of a world no engine runs.
#[track_caller]
fn play(game: &mut GameWorld) {
    open(game, TOWN);
    move_the_tree(game, Some(zone(TOWN)), 20.0);
    assert!(game.close_zone(zone(TOWN)));
    open(game, WOOD);
    move_the_tree(game, Some(zone(WOOD)), 10.0);
    stand(game, "Stone", 3.0);
}

/// Returns the save at `path`, which is removed.
#[track_caller]
fn take_file(path: &Path) -> SceneFile {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let _ = std::fs::remove_file(path);
    SceneFile::from_bytes(&bytes).expect("the save parses")
}

/// Returns the save to a file of this test's own, called `name`, of a game all in zones.
fn to_a_file(name: &str) -> GameSave {
    let name = format!("khora-sdk-{name}-{}.ksave", std::process::id());
    GameSave {
        path: std::env::temp_dir().join(name),
        level: None,
        goal: GOAL,
    }
}

/// Fails unless `outcome` is of a save written whole.
#[track_caller]
fn assert_written(outcome: Option<GameSaveOutcome>) {
    match outcome {
        Some(Ok(SaveEnd::Written(left_out))) => assert_eq!(left_out, []),
        other => panic!("the save was not written: {other:?}"),
    }
}

/// **A game all in zones is saved and loaded over no level**, at the call in a world no engine
/// runs, and finds the town as it left it.
#[test]
fn a_game_all_in_zones_is_filed_without_a_level() {
    let mut game = alone();
    play(&mut game);
    let save = to_a_file("no-level");
    let path = save.path.clone();
    let ticket = game.file_save_game(save);
    assert_written(game.take_save_outcome(ticket));
    let file = take_file(&path);
    assert_in_the_wood(&game);

    let mut again = alone();
    stand(&mut again, "Mine", 0.0);
    let ticket = again.file_load_game(&file, None);

    let outcome = again.take_load_outcome(ticket).expect("done at the call");
    assert!(outcome.expect("the game loads").is_clean());
    assert_in_the_wood(&again);
    assert_eq!(again.iter_entities().count(), game.iter_entities().count());
    open(&mut again, TOWN);
    let tree = the_one_of(&again, Some(zone(TOWN)), "Tree");
    assert_eq!(x(&again, tree), 20.0);
}

/// Returns a game in its house, played there and in its zones, and that house's file.
fn housed() -> (GameWorld, AssetUUID, SceneFile) {
    let (id, file) = house();
    let mut game = alone();
    let service = khora_sdk::SerializationService::new();
    let opened = service.replace_world(&file, game.inner_world_mut());
    opened.expect("the house opens");
    move_the_tree(&mut game, None, 30.0);
    play(&mut game);
    (game, id, file)
}

/// **A game in a level of its own holds its zones too**, saved and loaded at the call; over
/// another level, or none, it is refused and nothing changes.
#[test]
fn a_game_in_its_level_holds_its_zones() {
    let (mut game, id, file) = housed();
    let save = game.save_game(id, &file, GOAL).expect("the game saves");
    let mut again = alone();

    let read = again.load_game(&save, id, &file).expect("the game loads");

    assert!(read.is_clean(), "{read:?}");
    for game in [&game, &again] {
        assert_in_the_wood(game);
        assert_eq!(x(game, the_one_of(game, None, "Tree")), 30.0);
    }
    let count = again.iter_entities().count();
    for level in [level(TOWN), id].map(Some).into_iter().chain([None]) {
        let file = Arc::new(file.clone());
        let given = level.map(|id| GameLevel { id, file });
        let ticket = again.file_load_game(&save, given);
        let outcome = again.take_load_outcome(ticket).expect("done at the call");
        match outcome {
            Ok(_) => assert_eq!(level, Some(id)),
            Err(SerializationServiceError::OtherLevel { saved, loaded }) => {
                assert_ne!(level, Some(id));
                assert_eq!((saved, loaded), (Some(id), level));
            }
            Err(other) => panic!("{level:?}: {other}"),
        }
        assert_in_the_wood(&again);
        assert_eq!(again.iter_entities().count(), count);
    }
}

/// Returns an engine running a game over `project`, whose levels are the project's.
fn running(project: &Project) -> EngineCore<Game> {
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(Game, project.runtime());
    engine
}

/// Opens the wood as `zone` in the game `engine` runs, and waits for it.
#[track_caller]
fn arrive(engine: &mut EngineCore<Game>, zone: ZoneId) {
    let ticket = world(engine).open_zone_as(zone, level(WOOD));
    wait_for(engine, ticket.expect("it is not open"));
}

/// The two places of the game the engine runs, both of the wood's level.
fn places() -> [ZoneId; 2] {
    ["near", "far"].map(ZoneId::named)
}

/// Plays in the far place, left, then in the near one, of the game `engine` runs.
#[track_caller]
fn play_in(engine: &mut EngineCore<Game>) {
    let [near, far] = places();
    arrive(engine, far);
    move_the_tree(world(engine), Some(far), 20.0);
    assert!(world(engine).close_zone(far));
    arrive(engine, near);
    move_the_tree(world(engine), Some(near), 10.0);
}

/// Fails unless the game `engine` runs is as [`play_in`] left it, the far place found again.
#[track_caller]
fn assert_played(engine: &mut EngineCore<Game>) {
    let [near, far] = places();
    let game = world(engine);
    let mut expected = [
        (near, ZoneStage::Open),
        (far, ZoneStage::Closed { problem: None }),
    ];
    expected.sort_by_key(|(zone, _)| *zone);
    assert_eq!(stages(game), expected);
    assert_eq!(game.active_zone(), Some(near));
    assert_eq!(x(game, the_one_of(game, Some(near), "Tree")), 10.0);
    assert_eq!(game.zone_of(the(game, "Player")), None);
    arrive(engine, far);
    let game = world(engine);
    assert_eq!(x(game, the_one_of(game, Some(far), "Tree")), 20.0);
}

/// **A game the engine runs is saved off the frame with its zones**, as it was when filed, and
/// loaded off the frame by another run, with nothing to wire.
#[test]
fn a_game_the_engine_runs_is_saved_and_loaded_with_its_zones() {
    let project = Project::new();
    let mut engine = running(&project);
    play_in(&mut engine);
    let save = to_a_file("engine");
    let path = save.path.clone();
    let [near, _] = places();

    let ticket = world(&mut engine).file_save_game(save);
    move_the_tree(world(&mut engine), Some(near), 99.0);
    let mut outcome = None;
    for _ in 0..MAX_FRAMES {
        engine.tick();
        outcome = world(&mut engine).take_save_outcome(ticket);
        if outcome.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_written(outcome);
    let file = take_file(&path);

    let mut again = running(&project);
    let ticket = world(&mut again).file_load_game(&file, None);
    wait_for(&mut again, ticket);
    assert_played(&mut again);
    // In the run that saved it too, in the place of what it became.
    let ticket = world(&mut engine).file_load_game(&file, None);
    wait_for(&mut engine, ticket);
    assert_played(&mut engine);
}

/// **A game the engine runs is saved and loaded at the call too**, its zones going on through
/// the engine's frames after.
#[test]
fn a_game_the_engine_runs_is_loaded_at_the_call() {
    let project = Project::new();
    let mut engine = running(&project);
    let (id, file) = house();
    play_in(&mut engine);
    let save = world(&mut engine).save_game(id, &file, GOAL);
    let save = save.expect("the game saves");
    let mut again = running(&project);
    let [near, _] = places();
    arrive(&mut again, near);

    let read = world(&mut again).load_game(&save, id, &file);

    assert!(read.expect("the game loads").is_clean());
    assert_played(&mut again);
}

/// **A game whose loads a host's own hub lands is filed with its zones too**, those that hub
/// opened: the save filed holds what one at the call does.
#[test]
fn a_game_filed_holds_the_zones_its_hosts_hub_opened() {
    let hub = Arc::new(SceneLoadHub::new(Arc::default()));
    let mut game = alone();
    game.set_scene_loads(Arc::clone(&hub));
    let ticket = game.open_zone(level(WOOD)).expect("it is not open");
    hub.land_here(game.inner_world_mut());
    let outcome = game.take_load_outcome(ticket).expect("it landed");
    outcome.expect("the level reads");
    let zones = |file: &SceneFile| -> Vec<ZoneId> {
        let save = khora_sdk::khora_data::scene::SaveFile::read(file).expect("the save reads");
        save.zones.iter().map(|saved| saved.zone).collect()
    };
    let (id, house) = house();
    let at_the_call = game.save_game(id, &house, GOAL).expect("the game saves");
    assert_eq!(zones(&at_the_call), [zone(WOOD)], "at the call");

    let save = to_a_file("host-hub");
    let path = save.path.clone();
    let ticket = game.file_save_game(save);
    assert_written(game.take_save_outcome(ticket));

    assert_eq!(zones(&take_file(&path)), [zone(WOOD)], "filed");
}

/// **Going back puts back the zones a host's own hub opened**: one closed since is open again.
#[test]
fn going_back_reaches_the_zones_a_hosts_hub_opened() {
    let hub = Arc::new(SceneLoadHub::new(Arc::default()));
    let mut game = alone();
    game.set_scene_loads(Arc::clone(&hub));
    game.open_zone(level(WOOD)).expect("it is not open");
    hub.land_here(game.inner_world_mut());
    game.lay_checkpoint().expect("laid");
    assert!(game.close_zone(zone(WOOD)));

    assert!(game.return_to_checkpoint());

    let stages: Vec<_> = game.zones().into_iter().map(|zone| zone.stage).collect();
    assert_eq!(stages, [ZoneStage::Open]);
}
