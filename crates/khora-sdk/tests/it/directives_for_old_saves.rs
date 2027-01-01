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

//! What a studio says of old saves, `saves.ron` in its project, applied by the engine that loads
//! one: off the frame and at the call, once.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use khora_sdk::khora_data::scene::loading::LoadTicket;
use khora_sdk::khora_data::scene::record::ReportKind;
use khora_sdk::prelude::ecs::ZoneId;
use khora_sdk::{
    EngineCore, GameSave, GameWorld, LoadReport, SaveEnd, SceneFile, SerializationGoal,
};

use super::zones::{level, level_file, the, wait_for, world, x, zone, Game, Project, WOOD};

/// The most frames a save or a load may take to land, about 10 ms apart: a bound, never reached.
const MAX_FRAMES: usize = 500;

/// The file by which the tree of the wood, moved by the player, is where its level plants it.
const REPLANTED: &str = r#"[
    Forget(name: "replanted", level: "levels/wood.kscene", entity: 1, component: "Transform", path: "translation"),
]"#;

/// Returns an engine running a game over `project`, its wood open.
fn in_the_wood(project: &Project) -> EngineCore<Game> {
    let mut engine = running(project);
    let ticket = world(&mut engine).open_zone(level(WOOD));
    wait_for(&mut engine, ticket.expect("it is not open"));
    engine
}

/// Returns an engine running a game over `project`, no level open.
fn running(project: &Project) -> EngineCore<Game> {
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(Game, project.runtime());
    engine
}

/// Moves what `game` calls `name` to `to`.
#[track_caller]
fn carry(game: &mut GameWorld, name: &str, to: f32) {
    let one = the(game, name);
    game.update_transform(one, |place| place.translation.x = to);
}

/// Returns where the tree and the player of `game` stand.
#[track_caller]
fn places(game: &GameWorld) -> [f32; 2] {
    ["Tree", "Player"].map(|name| x(game, the(game, name)))
}

/// Plays frames until `ticket` landed, and returns what its load said.
#[track_caller]
fn landed(engine: &mut EngineCore<Game>, ticket: LoadTicket) -> LoadReport {
    for _ in 0..MAX_FRAMES {
        engine.tick();
        if let Some(outcome) = world(engine).take_load_outcome(ticket) {
            return outcome.expect("the game loads");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing landed within {MAX_FRAMES} frames");
}

/// Returns the save at `path`, written by the engine off the frame.
#[track_caller]
fn saved(engine: &mut EngineCore<Game>, path: &Path) -> SceneFile {
    let ticket = world(engine).file_save_game(GameSave {
        path: path.to_path_buf(),
        level: None,
        goal: SerializationGoal::EditorInterchange,
    });
    for _ in 0..MAX_FRAMES {
        engine.tick();
        if let Some(outcome) = world(engine).take_save_outcome(ticket) {
            assert!(matches!(outcome, Ok(SaveEnd::Written(_))), "{outcome:?}");
            let bytes = std::fs::read(path).expect("the save is there");
            let _ = std::fs::remove_file(path);
            return SceneFile::from_bytes(&bytes).expect("the save parses");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing was written within {MAX_FRAMES} frames");
}

/// Returns how many changes `report` says the directive `replanted` made.
fn replanted(report: &LoadReport) -> usize {
    let is_its = |kind: &ReportKind| match kind {
        ReportKind::Directed { directive } => directive == "replanted",
        _ => false,
    };
    let entries = report.entries.iter();
    entries.filter(|entry| is_its(&entry.kind)).count()
}

/// **A game loaded by its engine is as the studio's file says**, off the frame, once: what the
/// player does after is saved and found again.
#[test]
fn a_save_is_loaded_off_the_frame_as_the_studio_says() {
    let project = Project::new();
    let mut engine = in_the_wood(&project);
    carry(world(&mut engine), "Tree", 10.0);
    carry(world(&mut engine), "Player", 50.0);
    let name = format!("khora-sdk-directives-{}.ksave", std::process::id());
    let path = std::env::temp_dir().join(name);
    let save = saved(&mut engine, &path);
    let mut before = running(&project);
    let ticket = world(&mut before).file_load_game(&save, None);
    landed(&mut before, ticket);
    assert_eq!(places(world(&mut before)), [10.0, 50.0], "no directive");
    project.say_of_old_saves(REPLANTED);

    let mut again = running(&project);
    let ticket = world(&mut again).file_load_game(&save, None);
    let report = landed(&mut again, ticket);

    let game = world(&mut again);
    assert_eq!(places(game), [1.0, 50.0]);
    assert_eq!(game.zone_of(the(game, "Tree")), Some(zone(WOOD)));
    assert_eq!(replanted(&report), 1, "{report:?}");
    carry(game, "Tree", 20.0);
    let since = saved(&mut again, &path);
    let ticket = world(&mut again).file_load_game(&since, None);
    let report = landed(&mut again, ticket);
    assert_eq!(places(world(&mut again)), [20.0, 50.0]);
    assert_eq!(replanted(&report), 0, "{report:?}");
}

/// **A game loaded at the call is as the studio's file says**, once, and a game started since
/// needs nothing: its save is found as it was.
#[test]
fn a_save_is_loaded_at_the_call_as_the_studio_says() {
    let project = Project::new();
    let house = Arc::new(SceneFile::from_bytes(&level_file()).expect("the level parses"));
    let id = level("levels/house.kscene");
    let save = |engine: &mut EngineCore<Game>| {
        let game = world(engine);
        let goal = SerializationGoal::EditorInterchange;
        game.save_game(id, &house, goal).expect("the game saves")
    };
    let load = |save: &SceneFile| {
        let mut engine = running(&project);
        let read = world(&mut engine).load_game(save, id, &house);
        (engine, read.expect("the game loads"))
    };
    let tree = |engine: &mut EngineCore<Game>| {
        let game = world(engine);
        let wood: Option<ZoneId> = Some(zone(WOOD));
        let mut trees = game
            .iter_entities()
            .filter(|one| game.zone_of(*one) == wood);
        let one = trees.next().expect("the wood's tree");
        assert_eq!(trees.next(), None, "the player and the bag are the game's");
        one
    };
    let mut engine = in_the_wood(&project);
    carry(world(&mut engine), "Tree", 10.0);
    let old = save(&mut engine);
    let (mut before, _) = load(&old);
    let one = tree(&mut before);
    assert_eq!(x(world(&mut before), one), 10.0, "no directive");
    project.say_of_old_saves(REPLANTED);

    let (mut again, report) = load(&old);

    let one = tree(&mut again);
    assert_eq!(x(world(&mut again), one), 1.0);
    assert_eq!(replanted(&report), 1, "{report:?}");
    let mut new = in_the_wood(&project);
    carry(world(&mut new), "Tree", 30.0);
    let (mut new, report) = load(&save(&mut new));
    let one = tree(&mut new);
    assert_eq!(x(world(&mut new), one), 30.0, "a game started since");
    assert_eq!(replanted(&report), 0, "{report:?}");
}
