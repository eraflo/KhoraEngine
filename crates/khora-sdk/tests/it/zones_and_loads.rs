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

//! A saved game read in the place of one whose levels are open.

use std::sync::Arc;

use khora_sdk::prelude::ecs::{EntityId, Name, ZoneId};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{GameSave, GameWorld, LevelSource, SceneFile, SerializationGoal};

const HOUSE: &str = "levels/house.kscene";

/// Every level is the one held.
struct One(Vec<u8>);

impl LevelSource for One {
    fn level(&self, _: AssetUUID) -> Result<Vec<u8>, String> {
        Ok(self.0.clone())
    }
}

/// Returns a level holding a chair, and a game saved over it in which a lamp was made.
fn saved() -> (SceneFile, SceneFile) {
    let mut world = GameWorld::new();
    world.spawn(Name::new("Chair"));
    let goal = SerializationGoal::EditorInterchange;
    let service = khora_sdk::SerializationService::new();
    let level = service.save_world(world.inner_world(), goal);
    let level = level.expect("the level saves");
    let mut world = GameWorld::new();
    let opened = service.load_world(&level, world.inner_world_mut());
    opened.expect("the level opens");
    world.spawn(Name::new("Lamp"));
    let save = world.save_game(AssetUUID::new_v5(HOUSE), &level, goal);
    (level, save.expect("the game saves"))
}

fn names(world: &GameWorld) -> Vec<(String, Option<ZoneId>)> {
    let name = |entity: EntityId| {
        let name = world.get_component::<Name>(entity);
        let name = name.map_or_else(String::new, |name| name.as_str().to_owned());
        (name, world.zone_of(entity))
    };
    let mut names: Vec<_> = world.iter_entities().map(name).collect();
    names.sort();
    names
}

/// **A game read takes the place of the levels open**: none is known any longer, and what it
/// holds is the game's. One that is refused leaves them as they are.
#[test]
fn a_game_read_forgets_the_levels_open() {
    let (level, save) = saved();
    let mut world = GameWorld::new();
    world.set_levels(Arc::new(One(level.to_bytes())));
    let house = AssetUUID::new_v5(HOUSE);
    let ticket = world.open_zone(house).expect("it is not open");
    let opened = world.take_load_outcome(ticket);
    opened.expect("at the call").expect("the level reads");
    let zone = Some(ZoneId::of_level(house));
    let before = names(&world);
    assert_eq!(before, [("Chair".to_owned(), zone)]);

    let other = AssetUUID::new_v5("levels/other.kscene");
    assert!(world.load_game(&save, other, &level).is_err());
    assert_eq!((names(&world), world.active_zone()), (before, zone));
    assert_eq!(world.zones().len(), 1);

    let read = world.load_game(&save, house, &level);
    read.expect("the game reads");

    assert!(world.zones().is_empty());
    assert_eq!(world.active_zone(), None);
    let there = ["Chair", "Lamp"].map(|name| (name.to_owned(), None));
    assert_eq!(names(&world), there);
}

/// **A game that opened a zone is not saved as if it held one level**: both ways of saving
/// say so, and leave the former file alone.
#[test]
fn a_game_that_opened_a_zone_is_refused_a_save() {
    let (level, _) = saved();
    let house = AssetUUID::new_v5(HOUSE);
    let goal = SerializationGoal::EditorInterchange;
    let mut world = GameWorld::new();
    world.set_levels(Arc::new(One(level.to_bytes())));
    world.open_zone(house).expect("it opens");
    for step in ["open", "left"] {
        let refused = world.save_game(house, &level, goal);
        let why = refused.expect_err("a save holds one level").to_string();
        assert!(why.contains("zones"), "{step}: {why}");
        let path = std::env::temp_dir().join(format!("khora-zones-{}.save", std::process::id()));
        let ticket = world.file_save_game(GameSave {
            path: path.clone(),
            level: house,
            base: Arc::new(level.clone()),
            goal,
        });
        let outcome = world.take_save_outcome(ticket).expect("it ended");
        assert!(outcome.is_err(), "{step}");
        assert!(!path.exists(), "{step}");
        world.close_zone(ZoneId::of_level(house));
    }
}
