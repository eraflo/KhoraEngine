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

//! What a load that lacks something says, and what it does once told to go without.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;
use khora_data::ecs::{Dormant, World};
use khora_data::scene::loading::{LoadKind, LoadTicket};
use khora_data::scene::record::{LoadReport, ReportKind};
use khora_data::scene::{capture_subtree, collapse, lay_stamp, GameToOpen, SceneRecord};
use khora_io::scene_loads::LoadOutcome;
use khora_io::zones::ZoneStage;

use super::super::authors::{above, not_loaded};
use super::super::rig::{put, stand, zone_of_level, Journey};
use super::super::saved::{
    another, file_of, in_the_house, load, loaded, one_of, save, standing, trees_and_a_lamp, HOUSE,
};
use super::{
    assert_dormant, assert_same, author_with_a, dormant_in, give, going_without, ids, known,
    missing, part, playing_in, reopen, stamps_of, start, try_load_without, with_the_mod,
    without_the_mod, DUNGEON, LANTERN, RACK, SWORD, TOWN, WOOD,
};
use crate::stamped_project::{asset, bytes, stamp_bytes, Engine};

const CAVE: &str = "levels/cave.kscene";

const LEFT: ZoneStage = ZoneStage::Closed { problem: None };

/// A way to load a saved game, of the house, without some of what it needs.
type Load = fn(&mut Journey, &SceneFile, &[AssetUUID]) -> LoadOutcome;

/// Loads `save` at the call.
fn at_the_call(journey: &mut Journey, save: &SceneFile, without: &[AssetUUID]) -> LoadOutcome {
    let house = file_of(&journey.levels, HOUSE);
    let (hub, stamps) = (journey.engine.hub(), journey.engine.library());
    let game = GameToOpen {
        save,
        level: Some((asset(HOUSE), &house)),
        levels: &*journey.levels,
        without,
    };
    hub.load_game(&mut journey.engine.world, game, &*stamps)
}

/// Loads `save` filed, off the frame.
fn filed(journey: &mut Journey, save: &SceneFile, without: &[AssetUUID]) -> LoadOutcome {
    try_load_without(journey, save, HOUSE, without)
}

/// Returns a game in the wood and the dungeon of the mod, its house beside, a sword of the mod in
/// the player's bag: something was done in each, and to the sword and the wood's lantern.
fn among_the_modded() -> (Journey, PersistentId) {
    let mut journey = playing_in(HOUSE);
    let bag = journey.the("Bag");
    let sword = give(&mut journey, SWORD, bag);
    let gem = part(&journey, sword, "Gem");
    journey.walk(gem, 33.0);
    for path in [WOOD, DUNGEON] {
        journey.arrive(path);
        let tree = journey.the_one_of(zone_of_level(path), "Tree 1");
        journey.walk(tree, 10.0);
    }
    let lantern = journey.the("Lantern");
    journey.walk(lantern, 30.0);
    let sword = known(&journey, sword);
    (journey, sword)
}

/// Fails unless `report` says that `on`, and a zone that has no entity, were not loaded.
#[track_caller]
fn assert_told(report: &LoadReport, mut on: Vec<PersistentId>) {
    on.sort_unstable();
    assert_eq!(not_loaded(report), on, "{report:?}");
    let entries = report.entries.iter();
    let of_no_one = entries.filter(|entry| entry.entity.is_none());
    let kinds: Vec<_> = of_no_one.map(|entry| &entry.kind).collect();
    let [ReportKind::NotLoaded { .. }] = kinds[..] else {
        panic!("the dungeon is told once, on no one: {report:?}");
    };
}

/// **A game whose mod is gone is refused, all that is missing named**, then loads without it when
/// asked: the rest is there. Saved so, it is whole once the mod is back.
#[test]
fn a_missing_mod_is_refused_then_left_asleep_when_asked() {
    let (mut journey, sword) = among_the_modded();
    let file = save(&mut journey, Some(HOUSE));
    let [wood, dungeon] = [WOOD, DUNGEON].map(zone_of_level);
    for (way, load) in [("filed", filed as Load), ("at the call", at_the_call)] {
        let mut there = without_the_mod(&journey);
        stand(there.world(), "Mine", 0.0);
        let before = standing(&mut there);

        let refused = load(&mut there, &file, &[]).expect_err("the mod is gone");

        assert_eq!(refused.missing(), ids(&[LANTERN, SWORD, DUNGEON]), "{way}");
        assert_eq!(standing(&mut there), before, "{way}");

        let report = load(&mut there, &file, refused.missing());

        let report = report.unwrap_or_else(|error| panic!("{way}: {error}"));
        assert!(there.called("Mine").is_empty(), "{way}");
        assert_eq!(there.stage(wood), Some(ZoneStage::Open), "{way}");
        assert_eq!(there.stage(dungeon), Some(LEFT), "{way}");
        assert_eq!(there.engine.world.active_zone(), Some(wood), "{way}");
        assert_eq!(there.x(one_of(&there, Some(wood), "Tree 1")), 10.0, "{way}");
        let [player, bag] = ["Player", "Bag"].map(|name| there.the(name));
        assert_eq!(above(&there, bag), Some(player), "{way}");
        let asleep = assert_dormant(&there, sword, SWORD);
        assert_eq!(above(&there, asleep), Some(bag), "{way}");
        assert_eq!(dormant_in(&there, None), [asleep], "{way}");
        let [keeper] = dormant_in(&there, Some(wood))[..] else {
            panic!("{way}: one stands for all the wood lacks");
        };
        let keeper = known(&there, keeper);
        assert_dormant(&there, keeper, LANTERN);
        assert_told(&report, vec![sword, keeper]);
        for name in ["Sword", "Lantern", "Gem"] {
            assert!(there.called(name).is_empty(), "{way}: {name}");
        }

        let since = save(&mut there, Some(HOUSE));
        let mut back = loaded(&journey, &since, Some(HOUSE));
        reopen(&mut back);
        assert_same(&mut back, &mut journey, way);
    }
}

/// **A save made without a mod asks for it as the first did**: it holds what the mod's were, and
/// nothing of what stood for them.
#[test]
fn a_save_made_without_the_mod_asks_for_it_again() {
    let (mut journey, _) = among_the_modded();
    let file = save(&mut journey, Some(HOUSE));
    let mut there = without_the_mod(&journey);
    let first = missing(&mut there, &file, HOUSE, &[]);
    let (mut there, _) = going_without(&journey, &file, HOUSE);

    let since = save(&mut there, Some(HOUSE));

    // Accepted by the game that saved, and not by the one that loads. The dungeon is one left.
    let mut again = without_the_mod(&journey);
    assert_eq!(first, ids(&[LANTERN, SWORD, DUNGEON]));
    assert_eq!(
        missing(&mut again, &since, HOUSE, &[]),
        ids(&[LANTERN, SWORD])
    );
    let holds = |name: &str| {
        let mut windows = since.payload.windows(name.len());
        windows.any(|bytes| bytes == name.as_bytes())
    };
    assert!(holds("Traveller"), "a component is held by its name");
    assert!(!holds("Dormant"));
}

/// **All that is missing is named at once**, each once: what a level holds, what was given in
/// play, what a stamp that is there holds, and the levels of the zones open.
#[test]
fn all_that_is_missing_is_named_at_once() {
    let journey = with_the_mod();
    author_with_a(&journey, HOUSE, SWORD);
    author_with_a(&journey, TOWN, RACK);
    journey.levels.author(CAVE, trees_and_a_lamp);
    let mut journey = start(journey, HOUSE);
    let crate_ = journey.the("Crate");
    for path in [LANTERN, SWORD, RACK] {
        give(&mut journey, path, crate_);
    }
    for path in [WOOD, TOWN, DUNGEON, CAVE] {
        journey.arrive(path);
    }
    let file = save(&mut journey, Some(HOUSE));

    let mut there = without_the_mod(&journey);

    let all = ids(&[LANTERN, SWORD, DUNGEON, CAVE]);
    assert_eq!(missing(&mut there, &file, HOUSE, &[]), all);
}

/// Returns a stamp that holds itself, as a file of `stamp` would.
fn holding_itself(journey: &Journey, stamp: &str) -> SceneRecord {
    let stamps = stamps_of(journey, &[stamp]);
    let mut world = World::new();
    let root = put(&mut world, 1, "Root", 0.0);
    let inner = lay_stamp(&mut world, asset(stamp), &*stamps).expect("it is laid");
    assert!(world.set_parent(inner, Some(root)));
    let record = capture_subtree(&world, root).expect("it captures");
    collapse(&record, &*stamps).expect("it links to itself")
}

/// **What cannot be read is missing as what is not there**: a stamp damaged, empty or holding
/// itself, and a level damaged.
#[test]
fn what_cannot_be_read_is_missing_too() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    give(&mut journey, SWORD, crate_);
    journey.arrive(DUNGEON);
    let file = save(&mut journey, Some(HOUSE));
    let level = journey.levels.read(DUNGEON);
    let sword = [
        b"a shopping list".to_vec(),
        stamp_bytes(&SceneRecord::default()),
        stamp_bytes(&holding_itself(&journey, SWORD)),
    ];
    for (case, sword) in sword.into_iter().enumerate() {
        let mut there = without_the_mod(&journey);
        there.levels.write(DUNGEON, level.clone());
        there.project.write(SWORD, &sword);
        there.engine = Engine::over(&there.project);

        assert_eq!(
            missing(&mut there, &file, HOUSE, &[]),
            [asset(SWORD)],
            "case {case}"
        );

        there.levels.write(DUNGEON, b"a shopping list".to_vec());
        let both = missing(&mut there, &file, HOUSE, &[]);
        assert_eq!(both, ids(&[SWORD, DUNGEON]), "case {case}");
    }
}

/// Fails unless the load of ticket `ticket` is refused for lack of `lacks`.
#[track_caller]
fn assert_refused(there: &mut Journey, ticket: LoadTicket, lacks: &[AssetUUID], context: &str) {
    there.settle();
    let outcome = there.engine.hub().take_outcome(ticket);
    let refused = outcome
        .expect("it is done")
        .expect_err("it lacks something");
    assert_eq!(refused.missing(), lacks, "{context}");
}

/// **A scene and a zone name what they lack too**, all of it, and change nothing.
#[test]
fn a_scene_and_a_zone_name_what_they_lack() {
    let modded = with_the_mod();
    let stamps = stamps_of(&modded, &[LANTERN, RACK, SWORD]);
    modded.levels.author_with(WOOD, stamps.clone(), |world| {
        for stamp in [LANTERN, RACK, LANTERN] {
            lay_stamp(world, asset(stamp), &*stamps).expect("the stamp is laid");
        }
    });
    let mut there = without_the_mod(&modded);
    stand(there.world(), "Mine", 0.0);
    let before = standing(&mut there);
    let wood = bytes(&file_of(&there.levels, WOOD));
    for kind in [LoadKind::Add(wood.clone()), LoadKind::Replace(wood)] {
        let context = format!("{kind:?}");
        let ticket = there.engine.file(kind);
        assert_refused(&mut there, ticket, &ids(&[LANTERN, SWORD]), &context);
        assert_eq!(standing(&mut there), before, "{context}");
    }
    for (path, lacks) in [(WOOD, vec![LANTERN, SWORD]), (DUNGEON, vec![DUNGEON])] {
        let ticket = there.open(path);
        assert_refused(&mut there, ticket, &ids(&lacks), path);
        assert_eq!(standing(&mut there), before, "{path}");
    }
}

/// **What is missing and was not accepted still refuses the load**, and it alone is named.
#[test]
fn what_is_not_accepted_still_refuses() {
    let (mut journey, _) = among_the_modded();
    let file = save(&mut journey, Some(HOUSE));
    let mut there = without_the_mod(&journey);
    let all = [LANTERN, SWORD, DUNGEON];
    for path in all {
        let others = all.map(asset).into_iter();
        let accepted: Vec<_> = others.filter(|id| *id != asset(path)).collect();
        assert_eq!(missing(&mut there, &file, HOUSE, &accepted), [asset(path)]);

        let mut left = ids(&all);
        left.retain(|id| *id != asset(path));
        assert_eq!(missing(&mut there, &file, HOUSE, &[asset(path)]), left);
    }
}

/// **To go without what the game does not need changes nothing**: the same world, and the same
/// save after.
#[test]
fn nothing_missing_changes_nothing() {
    let mut journey = in_the_house(&[TOWN, WOOD]);
    for path in [TOWN, WOOD] {
        journey.arrive(path);
        let tree = one_of(&journey, Some(zone_of_level(path)), "Tree 1");
        journey.walk(tree, 10.0);
    }
    journey.leave(TOWN);
    let file = save(&mut journey, Some(HOUSE));
    let [mut plain, mut without] = [another(&journey), another(&journey)];
    load(&mut plain, &file, Some(HOUSE));

    let accepted = ids(&[SWORD, LANTERN, DUNGEON]);
    let report = try_load_without(&mut without, &file, HOUSE, &accepted);

    assert!(report.expect("the game loads").is_clean());
    let world = &without.engine.world;
    let dormant = |one: &EntityId| world.get::<Dormant>(*one).is_some();
    assert_eq!(world.iter_entities().filter(dormant).count(), 0);
    assert_same(&mut without, &mut plain, "nothing is missing");
    let saves = [&mut without, &mut plain].map(|game| save(game, Some(HOUSE)).to_bytes());
    assert_eq!(saves[0], saves[1]);
}
