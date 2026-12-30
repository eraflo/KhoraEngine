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

//! What a game that opened zones saves of them, until it knows none.

use std::sync::Arc;

use khora_sdk::khora_data::scene::SaveFile;
use khora_sdk::prelude::ecs::Name;
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{GameWorld, LevelSource, SceneFile, SerializationGoal, SerializationService};

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// Holds the level of the house alone.
struct House(Vec<u8>);

impl LevelSource for House {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        let is_house = id == house();
        is_house
            .then(|| self.0.clone())
            .ok_or_else(|| format!("no level {id}"))
    }
}

fn house() -> AssetUUID {
    AssetUUID::new_v5("levels/house.kscene")
}

/// Returns a level holding a chair, and a game in it that can open the house.
fn in_the_house() -> (SceneFile, GameWorld) {
    let mut author = GameWorld::new();
    author.spawn(Name::new("Chair"));
    let service = SerializationService::new();
    let level = service.save_world(author.inner_world(), GOAL);
    let level = level.expect("the level saves");
    let mut world = GameWorld::new();
    let opened = service.load_world(&level, world.inner_world_mut());
    opened.expect("the level opens");
    world.set_levels(Arc::new(House(level.to_bytes())));
    (level, world)
}

#[track_caller]
fn open_the_house(world: &mut GameWorld) {
    let ticket = world.open_zone(house()).expect("it is not open");
    let landed = world.take_load_outcome(ticket).expect("at the call");
    landed.expect("the level reads");
}

/// **A level that could not be opened leaves the game one to save.**
#[test]
fn a_game_whose_opening_failed_is_saved() {
    let (level, mut world) = in_the_house();
    let nowhere = AssetUUID::new_v5("levels/nowhere.kscene");
    let ticket = world.open_zone(nowhere).expect("it is filed");
    let outcome = world.take_load_outcome(ticket).expect("at the call");
    assert!(outcome.is_err(), "premise: there is no such level");

    assert!(world.save_game(house(), &level, GOAL).is_ok());
}

/// Returns how many zones the save `world` gives holds.
#[track_caller]
fn zones_saved(world: &mut GameWorld, level: &SceneFile) -> usize {
    let save = world.save_game(house(), level, GOAL);
    let save = SaveFile::read(&save.expect("the game saves"));
    save.expect("the save reads").zones.len()
}

/// **A save holds the zones the game knows**: none once it went back to before its first, nor
/// once it read a save that had none.
#[test]
fn a_game_back_to_one_level_is_saved_without_a_zone() {
    let (level, mut world) = in_the_house();
    let save = world.save_game(house(), &level, GOAL);
    let save = save.expect("no zone is open");
    world.lay_checkpoint().expect("few are laid");
    open_the_house(&mut world);
    assert_eq!(zones_saved(&mut world, &level), 1);

    assert!(world.return_to_checkpoint());
    assert_eq!(zones_saved(&mut world, &level), 0);

    open_the_house(&mut world);
    let read = world.load_game(&save, house(), &level);
    read.expect("the game reads");
    assert_eq!(zones_saved(&mut world, &level), 0);
}
