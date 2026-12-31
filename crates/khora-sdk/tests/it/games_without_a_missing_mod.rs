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

//! A saved game loaded by its `GameWorld` without the mod it was played with: at the call, and
//! filed; and a zone left that lacks it, opened once the player accepts.

use std::sync::Arc;

use khora_sdk::khora_core::ecs::PersistentId;
use khora_sdk::khora_data::ecs::Dormant;
use khora_sdk::khora_data::scene::{capture_subtree, lay_stamp, SceneRecord, StampSource};
use khora_sdk::prelude::ecs::{EntityId, Name};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    GameLevel, GameWorld, LevelSource, LoadOutcome, SceneFile, SceneLoadHub, SerializationGoal,
    SerializationService,
};

use super::zones::{level, open, stand, the, x, zone, WOOD};

const HOUSE: &str = "levels/house.kscene";

/// The stamp of the mod.
const LANTERN: &str = "mods/lantern.kstamp";

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// The mod, whose one stamp is a lantern.
struct Mod(SceneRecord);

impl StampSource for Mod {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let is_it = id == level(LANTERN);
        is_it
            .then(|| self.0.clone())
            .ok_or_else(|| format!("no stamp {id}"))
    }
}

/// Two levels: a house, and a wood that holds a lantern of the mod.
struct Levels([Vec<u8>; 2]);

impl LevelSource for Levels {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        let known = [HOUSE, WOOD].map(level);
        let place = known.iter().position(|known| *known == id);
        let place = place.ok_or_else(|| format!("nobody wrote the level {id}"))?;
        Ok(self.0[place].clone())
    }
}

/// A game with a mod, and the levels it goes through.
struct Modded {
    stamps: Arc<Mod>,
    levels: Arc<Levels>,
}

impl Modded {
    fn new() -> Self {
        let mut world = GameWorld::new();
        let lantern = stand(&mut world, "Lantern", 0.0);
        author(&mut world, lantern, 1);
        let record = capture_subtree(world.inner_world(), lantern);
        let stamps = Arc::new(Mod(record.expect("the lantern captures")));
        let write = |has_a_lantern: bool| {
            let mut world = GameWorld::new();
            let tree = stand(&mut world, "Tree", 1.0);
            author(&mut world, tree, 1);
            if has_a_lantern {
                let laid = lay_stamp(world.inner_world_mut(), level(LANTERN), &*stamps);
                laid.expect("the lantern is laid");
            }
            let service = SerializationService::with_stamps(stamps.clone());
            let file = service.save_world(world.inner_world(), GOAL);
            file.expect("the level saves").to_bytes()
        };
        let levels = Arc::new(Levels([write(false), write(true)]));
        Self { stamps, levels }
    }

    /// Returns the file of the house.
    fn house(&self) -> SceneFile {
        SceneFile::from_bytes(&self.levels.0[0]).expect("the level parses")
    }

    /// Returns a world no engine runs, the mod there or not.
    fn world(&self, has_the_mod: bool) -> GameWorld {
        let mut world = GameWorld::new();
        world.set_levels(self.levels.clone());
        if has_the_mod {
            world.set_stamps(self.stamps.clone());
        }
        world
    }

    /// Returns a game in its house and in the wood, its tree at 10 and its lantern at 30.
    fn played(&self) -> GameWorld {
        let mut game = self.world(true);
        let service = SerializationService::new();
        let opened = service.replace_world(&self.house(), game.inner_world_mut());
        opened.expect("the house opens");
        open(&mut game, WOOD);
        for (one, to) in [(tree(&game), 10.0), (the(&game, "Lantern"), 30.0)] {
            game.update_transform(one, |place| place.translation.x = to);
        }
        game
    }

    /// Returns the save of `game`, in its house.
    #[track_caller]
    fn save(&self, game: &mut GameWorld) -> SceneFile {
        let saved = game.save_game(level(HOUSE), &self.house(), GOAL);
        saved.unwrap_or_else(|error| panic!("the game saves: {error}"))
    }

    /// Fails unless `save` is, with the mod, the game [`played`](Self::played).
    #[track_caller]
    fn assert_whole(&self, save: &SceneFile, way: &str) {
        let mut back = self.world(true);
        let read = back.load_game(save, level(HOUSE), &self.house());
        assert!(read.expect("the mod is there").is_clean(), "{way}");
        if back.zone_of(tree_or_house(&back)).is_none() {
            open(&mut back, WOOD);
        }
        assert_eq!(x(&back, tree(&back)), 10.0, "{way}");
        assert_eq!(x(&back, the(&back, "Lantern")), 30.0, "{way}");
        assert_eq!(dormant(&back), 0, "{way}");
    }
}

/// Makes `one` the entity `n` of its author.
fn author(world: &mut GameWorld, one: EntityId, n: u64) {
    let world = world.inner_world_mut();
    world.set_persistent_id(one, PersistentId::authored(n));
}

/// Returns the trees of `game`, the wood's first.
fn trees(game: &GameWorld) -> Vec<EntityId> {
    let is_tree = |one: &EntityId| {
        let known = game.get_component::<Name>(*one);
        known.is_some_and(|known| known.as_str() == "Tree")
    };
    let mut trees: Vec<EntityId> = game.iter_entities().filter(is_tree).collect();
    trees.sort_by_key(|one| game.zone_of(*one).is_none());
    trees
}

/// Returns the wood's tree if the wood is open, the house's if not.
#[track_caller]
fn tree_or_house(game: &GameWorld) -> EntityId {
    *trees(game).first().expect("the house has one")
}

/// Returns the tree of the wood, open.
#[track_caller]
fn tree(game: &GameWorld) -> EntityId {
    let tree = tree_or_house(game);
    assert_eq!(game.zone_of(tree), Some(zone(WOOD)));
    tree
}

/// Returns how many of `game` are dormant.
fn dormant(game: &GameWorld) -> usize {
    let is_dormant = |one: &EntityId| game.get_component::<Dormant>(*one).is_some();
    game.iter_entities().filter(is_dormant).count()
}

/// A way to load a game in its house, all of it there but the ids given.
type Load = fn(&Modded, &mut GameWorld, &SceneFile, &[AssetUUID]) -> LoadOutcome;

/// Loads `save` at the call, by the plain call when nothing is to be gone without.
fn at_the_call(
    modded: &Modded,
    game: &mut GameWorld,
    save: &SceneFile,
    without: &[AssetUUID],
) -> LoadOutcome {
    let house = modded.house();
    if without.is_empty() {
        game.load_game(save, level(HOUSE), &house)
    } else {
        game.load_game_without(save, level(HOUSE), &house, without)
    }
}

/// Loads `save` filed: landed by the hub of a host, or at once in a world without one.
fn filed(
    modded: &Modded,
    game: &mut GameWorld,
    save: &SceneFile,
    without: &[AssetUUID],
) -> LoadOutcome {
    let house = GameLevel {
        id: level(HOUSE),
        file: Arc::new(modded.house()),
    };
    let ticket = game.file_load_game_without(save, Some(house), without);
    if let Some(hub) = game.scene_loads().cloned() {
        assert!(game.take_load_outcome(ticket).is_none(), "it is filed");
        hub.land_here(game.inner_world_mut());
    }
    game.take_load_outcome(ticket).expect("it is done")
}

/// **A game whose mod is gone is loaded without it once asked**, at the call and filed, and saved
/// so, it is whole once the mod is back.
#[test]
fn a_game_is_loaded_without_its_missing_mod() {
    let modded = Modded::new();
    let save = modded.save(&mut modded.played());
    let ways: [(&str, Load, bool); 3] = [
        ("at the call", at_the_call, false),
        ("filed, no engine", filed, false),
        ("filed, by a host", filed, true),
    ];
    for (way, load, has_a_hub) in ways {
        let mut there = modded.world(false);
        if has_a_hub {
            there.set_scene_loads(Arc::new(SceneLoadHub::new(Arc::default())));
        }

        let refused = load(&modded, &mut there, &save, &[]).expect_err("the mod is gone");

        assert_eq!(refused.missing(), [level(LANTERN)], "{way}");
        assert_eq!(there.iter_entities().count(), 0, "{way}");

        let read = load(&modded, &mut there, &save, refused.missing());

        read.unwrap_or_else(|error| panic!("{way}: {error}"));
        assert_eq!(x(&there, tree(&there)), 10.0, "{way}");
        assert_eq!(dormant(&there), 1, "{way}");
        modded.assert_whole(&modded.save(&mut there), way);
    }
}

/// **A zone left that lacks a mod opens once the game goes without it**, and says why until then.
#[test]
fn a_zone_left_opens_once_the_game_goes_without() {
    let modded = Modded::new();
    let mut game = modded.played();
    assert!(game.close_zone(zone(WOOD)));
    let save = modded.save(&mut game);
    let mut there = modded.world(false);
    let read = there.load_game(&save, level(HOUSE), &modded.house());
    assert!(read.expect("the wood is not read").is_clean());
    let ticket = there.open_zone(level(WOOD)).expect("it is left");
    let outcome = there.take_load_outcome(ticket).expect("at the call");
    let refused = outcome.expect_err("its lantern is missing");
    assert_eq!(refused.missing(), [level(LANTERN)]);

    there.go_without(refused.missing());
    open(&mut there, WOOD);

    assert_eq!(x(&there, tree(&there)), 10.0);
    assert_eq!(dormant(&there), 1);
    modded.assert_whole(&modded.save(&mut there), "open");
    assert!(there.close_zone(zone(WOOD)));
    modded.assert_whole(&modded.save(&mut there), "left");
}
