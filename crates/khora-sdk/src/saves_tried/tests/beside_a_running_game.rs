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

//! What a trial says of a save is what the running game says of it, loaded off the frame.

use std::sync::Arc;

use khora_core::ecs::{PersistentId, ZoneId};
use khora_data::scene::{capture_subtree, lay_stamp, SceneRecord, StampSource};
use khora_io::asset::signing::PackKey;

use super::{carry, level, open, stand, Today, Version, GOAL, HOUSE, TOWN, WOOD};
use super::{AssetUUID, EngineApp, EntityId, GameWorld, InputEvent, PhaseProvider, Runtime};
use super::{SceneFile, SerializationService, TriedSave, WindowConfig, ZoneStage};
use crate::game_assets::open_game_assets_with;
use crate::game_seal::GameSeal;
use crate::prelude::ecs::{Name, Transform, Traveller};
use crate::run_default::tests::{frames_until, profiles_scratch};
use crate::{EngineCore, GameLevel};

/// A game that does nothing of its own, run frame by frame.
struct Idle;

impl PhaseProvider for Idle {}
impl EngineApp for Idle {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Idle
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {}
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// Returns the game packed for `today`, started.
#[track_caller]
fn started(today: &Today) -> EngineCore<Idle> {
    std::env::set_var(khora_io::profiles::PROFILES_VAR, profiles_scratch());
    let key: Option<PackKey> = Some(today.game.pack_key());
    let mut runtime = crate::winit_adapters::engine_runtime();
    let opened = open_game_assets_with::<Idle>(&mut runtime, &today.exe_dir, key);
    opened.expect("the pack opens");
    let mut engine = EngineCore::<Idle>::new();
    engine.bootstrap_sealed(Idle, runtime, &GameSeal::new(&today.exe_dir, key));
    engine
}

/// Returns what the game packed for `today` says, running, of `save` loaded off the frame, then of
/// each zone it left opened.
#[track_caller]
fn running(today: &Today, version: &Version, save: &SceneFile) -> TriedSave {
    let mut engine = started(today);
    let game = engine.game_world_mut().expect("bootstrapped");
    let house = GameLevel {
        id: level(HOUSE),
        file: Arc::new(version.house()),
    };
    let ticket = game.file_load_game(save, Some(house));
    let mut tried = TriedSave {
        name: "slot.ksave".to_owned(),
        ..TriedSave::default()
    };
    let mut said = Vec::new();
    let mut outcome = None;
    frames_until(&mut engine, "the game did not land", |engine| {
        let game = engine.game_world_mut().expect("bootstrapped");
        outcome = game.take_load_outcome(ticket);
        outcome.is_some()
    });
    said.extend(outcome.take().expect("landed").expect("it loads").entries);
    let zones = engine.game_world_mut().expect("bootstrapped").zones();
    for left in zones {
        if !matches!(left.stage, ZoneStage::Closed { .. }) {
            continue;
        }
        let game = engine.game_world_mut().expect("bootstrapped");
        let ticket = game.open_zone_as(left.zone, left.level);
        let ticket = ticket.expect("it is left");
        frames_until(&mut engine, "the zone did not land", |engine| {
            let game = engine.game_world_mut().expect("bootstrapped");
            outcome = game.take_load_outcome(ticket);
            outcome.is_some()
        });
        said.extend(outcome.take().expect("landed").expect("it opens").entries);
    }
    tried.note(&said);
    tried
}

/// Fails unless the trial says of `save` what the running game does; returns it.
#[track_caller]
fn assert_as_running(tag: &str, version: &Version, save: &SceneFile) -> TriedSave {
    let today = Today::pack(tag, version);
    let running = running(&today, version, save);
    let tried = today.says_of(save);
    assert_eq!(tried, running);
    tried
}

fn named(world: &GameWorld, name: &str) -> EntityId {
    let is_it = |one: &EntityId| {
        let known = world.get_component::<Name>(*one);
        known.is_some_and(|known| known.as_str() == name)
    };
    world.iter_entities().find(is_it).expect("it is there")
}

/// Returns the file of a level with a tree at `tree`, and a traveller called `who` at `at`.
fn with_a_traveller(tree: f32, who: &str, at: f32) -> Vec<u8> {
    let mut world = GameWorld::new();
    let tree = stand(&mut world, "Oak", tree);
    let one = stand(&mut world, who, at);
    let name = who.to_owned();
    world.add_component(one, Traveller { name });
    let inner = world.inner_world_mut();
    inner.set_persistent_id(tree, PersistentId::authored(7));
    inner.set_persistent_id(one, PersistentId::authored(9));
    let file = SerializationService::new().save_world(world.inner_world(), GOAL);
    file.expect("the level saves").to_bytes()
}

fn house() -> Version {
    Version::default().with_level(HOUSE, &[(1, "Tree", 1.0)])
}

/// **A traveller gone from a zone left is told once**, where the patch changed it too.
#[test]
fn a_traveller_gone_from_a_zone_left_is_told_once() {
    let version = |tree: f32, hero: f32| {
        let mut version = house().with_level(TOWN, &[(8, "Well", 1.0)]);
        version
            .levels
            .push((WOOD, with_a_traveller(tree, "Hero", hero)));
        version
    };
    let old = version(1.0, 1.0);
    let mut game = old.at_home();
    open(&mut game, WOOD);
    open(&mut game, TOWN);
    carry(&mut game, "Hero", 10.0);
    let hero = named(&game, "Hero");
    assert!(game.move_to_zone(hero, Some(ZoneId::of_level(level(TOWN)))));
    assert!(game.close_zone(ZoneId::of_level(level(WOOD))));
    let save = old.save(&mut game);

    let tried = assert_as_running("trial-traveller", &version(1.0, 2.0), &save);

    let [one] = &tried.conflicts[..] else {
        panic!("one thing is in conflict: {tried:?}");
    };
    assert!(!one.contains("other"), "{one}");
}

/// **Two zones of one level are each told of**, one open and one left.
#[test]
fn two_zones_of_one_level_are_each_told_of() {
    let old = house().with_level(WOOD, &[(7, "Oak", 1.0)]);
    let mut game = old.at_home();
    for (place, to) in [("north", 10.0), ("south", 20.0)] {
        let zone = ZoneId::of_level(AssetUUID::new_v5(place));
        let ticket = game.open_zone_as(zone, level(WOOD)).expect("not open");
        let outcome = game.take_load_outcome(ticket).expect("at the call");
        outcome.expect("it opens");
        carry(&mut game, "Oak", to);
        if place == "north" {
            assert!(game.close_zone(zone));
        }
    }
    let save = old.save(&mut game);
    let patched = house().with_level(WOOD, &[(7, "Oak", 2.0)]);

    let tried = assert_as_running("trial-two-of-one", &patched, &save);

    let [one] = &tried.conflicts[..] else {
        panic!("one line: {tried:?}");
    };
    assert!(one.contains("1 other"), "{one}");
}

const CRATE: &str = "stamps/crate.kstamp";

struct One(SceneRecord);

impl StampSource for One {
    fn stamp(&self, _id: AssetUUID) -> Result<SceneRecord, String> {
        Ok(self.0.clone())
    }
}

/// Returns the version whose house holds an imprint of a crate at `x`.
fn with_an_imprint(x: f32) -> (Version, Arc<One>) {
    let mut world = GameWorld::new();
    let made = stand(&mut world, "Crate", 0.0);
    let lid = stand(&mut world, "Lid", x);
    world.set_parent(lid, Some(made));
    let inner = world.inner_world_mut();
    inner.set_persistent_id(made, PersistentId::authored(3));
    inner.set_persistent_id(lid, PersistentId::authored(4));
    let record = capture_subtree(world.inner_world(), made).expect("it captures");
    let encoding = khora_data::scene::CompactEncoding;
    let stamp = khora_data::scene::write_scene_file(&record, &encoding).expect("it writes");
    let stamps = Arc::new(One(record));
    let mut world = GameWorld::new();
    lay_stamp(world.inner_world_mut(), level(CRATE), &*stamps).expect("it is laid");
    let service = SerializationService::with_stamps(stamps.clone());
    let file = service.save_world(world.inner_world(), GOAL);
    let mut version = Version::default();
    let house = file.expect("the level saves").to_bytes();
    version.levels.push((HOUSE, house));
    version.levels.push((CRATE, stamp.to_bytes()));
    (version, stamps)
}

/// **What a patched stamp changes of an imprint the player changed is told.**
#[test]
fn a_conflict_with_a_patched_stamp_is_told() {
    let (old, stamps) = with_an_imprint(1.0);
    let mut game = old.world();
    game.set_stamps(stamps.clone());
    let opened = SerializationService::with_stamps(stamps)
        .replace_world(&old.house(), game.inner_world_mut());
    opened.expect("the house opens");
    let lid = named(&game, "Lid");
    game.update_transform(lid, |place: &mut Transform| place.translation.x = 10.0);
    let save = old.save(&mut game);
    let (mut patched, _) = with_an_imprint(2.0);
    // The level links to the stamp alone: its own file did not change.
    patched.levels[0] = old.levels[0].clone();

    let tried = assert_as_running("trial-stamp", &patched, &save);

    assert_eq!(tried.conflicts.len(), 1, "{tried:?}");
}

/// **What was moved out of a zone left is told once**, where the patch changed it too.
#[test]
fn what_was_moved_out_of_a_zone_left_is_told_once() {
    let version = |chest: f32| {
        house()
            .with_level(TOWN, &[(8, "Well", 1.0)])
            .with_level(WOOD, &[(7, "Oak", 1.0), (9, "Chest", chest)])
    };
    let old = version(1.0);
    for to in [None, Some(ZoneId::of_level(level(TOWN)))] {
        let mut game = old.at_home();
        open(&mut game, WOOD);
        open(&mut game, TOWN);
        carry(&mut game, "Chest", 10.0);
        let chest = named(&game, "Chest");
        assert!(game.move_to_zone(chest, to));
        assert!(game.close_zone(ZoneId::of_level(level(WOOD))));
        let save = old.save(&mut game);

        let tried = assert_as_running("trial-moved", &version(2.0), &save);

        let [one] = &tried.conflicts[..] else {
            panic!("one thing is in conflict: {tried:?}");
        };
        assert!(!one.contains("other"), "{one}");
    }
}

/// Returns the version whose house has a watchman who runs the behavior `script` declares.
fn with_a_watchman(script: &'static str) -> Version {
    let mut version = Version {
        script: Some(script),
        ..Version::default()
    };
    let mut world = version.world();
    let watchman = stand(&mut world, "Watchman", 0.0);
    let attached = world.add_declared_component(watchman, "Round", &[]);
    attached.expect("the script declares it");
    let inner = world.inner_world_mut();
    inner.set_persistent_id(watchman, PersistentId::authored(1));
    let file = SerializationService::new().save_world(world.inner_world(), GOAL);
    let file = file.expect("the level saves").to_bytes();
    version.levels.push((HOUSE, file));
    version
}

/// **What a script was in the middle of is tried as the running game takes it up.**
#[test]
fn a_behavior_saved_as_it_waits_is_tried_as_the_game_takes_it_up() {
    let old = with_a_watchman(
        "behavior Round {
            int steps = 0;
            int lamps = 0;
            async void Walk() { steps += 1; lamps += 2; await 1000.0s; steps += 1; }
            void OnSpawn() { Walk(); }
        }",
    );
    let before = Today::pack("trial-round-before", &old);
    let mut engine = started(&before);
    let game = engine.game_world_mut().expect("bootstrapped");
    let opened = SerializationService::new().replace_world(&old.house(), game.inner_world_mut());
    opened.expect("the house opens");
    let has_walked = |engine: &mut EngineCore<Idle>| {
        let game = engine.game_world_mut().expect("bootstrapped");
        let (watchman, world) = (named(game, "Watchman"), game.inner_world());
        let key = world.components().key_named("Round").expect("declared");
        let row = world.declared_row(watchman, key).expect("he runs it");
        let walked = ("steps".to_owned(), khora_core::script::ScriptValue::Int(1));
        row.contains(&walked)
    };
    frames_until(&mut engine, "he did not walk", has_walked);
    let save = old.save(engine.game_world_mut().expect("bootstrapped"));
    drop(engine);
    let patched = with_a_watchman(
        "behavior Round {
            int steps = 0;
            async void Walk() { steps += 1; await 1000.0s; steps += 1; }
            void OnSpawn() { Walk(); }
        }",
    );

    let tried = assert_as_running("trial-round", &patched, &save);

    let [lost] = &tried.lost[..] else {
        panic!("the lamps he lit are lost: {tried:?}");
    };
    assert!(lost.contains("lamps"), "{lost}");
}

/// **A save over a level whose stamp is gone is refused**, the stamp named.
#[test]
fn a_save_over_a_level_whose_stamp_is_gone_is_refused() {
    let (old, stamps) = with_an_imprint(1.0);
    let mut game = old.world();
    game.set_stamps(stamps.clone());
    let opened = SerializationService::with_stamps(stamps)
        .replace_world(&old.house(), game.inner_world_mut());
    opened.expect("the house opens");
    let save = old.save(&mut game);
    let mut patched = old.clone();
    patched.levels.pop();

    let tried = Today::pack("trial-stamp-gone", &patched).says_of(&save);

    let refused = tried.refused.expect("its crate is nowhere");
    assert!(refused.contains(&level(CRATE).to_string()), "{refused}");
}
