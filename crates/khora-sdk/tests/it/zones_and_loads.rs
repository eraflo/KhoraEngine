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

use khora_sdk::khora_data::scene::SaveFile;
use khora_sdk::prelude::ecs::{EntityId, Name, ZoneId};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{GameSave, GameWorld, LevelSource, SceneFile, SerializationGoal};

use super::game_saves::game_level;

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

/// Returns where the zones of the save `file` stand: each, and whether it was open.
fn zones_in(file: &SceneFile) -> Vec<(ZoneId, bool)> {
    let save = SaveFile::read(file).expect("the save reads");
    let zones = save.zones.iter();
    zones.map(|saved| (saved.zone, saved.is_open)).collect()
}

/// **A game that opened a zone is saved with it**, open or left, at the call and filed alike:
/// read again, the chair is of its zone, not of the game.
#[test]
fn a_game_that_opened_a_zone_is_saved_with_it() {
    let (level, _) = saved();
    let house = AssetUUID::new_v5(HOUSE);
    let zone = ZoneId::of_level(house);
    let goal = SerializationGoal::EditorInterchange;
    let mut world = GameWorld::new();
    world.set_levels(Arc::new(One(level.to_bytes())));
    world.open_zone(house).expect("it opens");
    for is_open in [true, false] {
        let at_once = world.save_game(house, &level, goal);
        let at_once = at_once.expect("the game saves");
        assert_eq!(zones_in(&at_once), [(zone, is_open)]);
        let path = std::env::temp_dir().join(format!("khora-zones-{}.save", std::process::id()));
        let ticket = world.file_save_game(GameSave {
            path: path.clone(),
            level: game_level(house, &level),
            goal,
        });
        let outcome = world.take_save_outcome(ticket).expect("it ended");
        outcome.expect("the game is written");
        let bytes = std::fs::read(&path).expect("the file is there");
        let _ = std::fs::remove_file(&path);
        assert!(bytes == at_once.to_bytes(), "open: {is_open}, other bytes");

        let mut read = GameWorld::new();
        read.set_levels(Arc::new(One(level.to_bytes())));
        let loaded = read.load_game(&at_once, house, &level);
        loaded.expect("the game reads");
        // The level of the game itself holds a chair too, which nobody ever opened.
        let there = names(&read);
        let of_the_zone = there.iter().filter(|(_, of)| *of == Some(zone));
        assert_eq!(of_the_zone.count(), usize::from(is_open));
        assert_eq!(read.zones(), world.zones());
        world.close_zone(zone);
    }
}
