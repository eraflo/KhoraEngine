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

//! A game saved, its levels edited since by their authors, and loaded.

use khora_core::ecs::{PersistentId, ZoneId};
use khora_data::ecs::World;
use khora_data::scene::record::{LoadReport, ReportEntry, ReportKind};
use khora_io::zones::ZoneStage;

use super::rig::{make_traveller, placed, put, stand, zone_of_level, Journey};
use super::saved::{
    another, assert_same_game, in_the_house, load, loaded, one_of, save, standing, try_load, HOUSE,
};
use crate::stamped_project::{asset, edited, rename, stamp_bytes, Engine, TURRET};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const FORT: &str = "levels/fort.kscene";

/// Edits a level as its author does: the first tree, which the player moved, and the third are
/// moved, a well is dug.
fn patch(world: &mut World) {
    for (n, x) in [(1, 200.0), (3, 300.0)] {
        let tree = world.entity_with_id(PersistentId::authored(n));
        assert!(world.set_component(tree.expect("a tree"), placed(x)));
    }
    put(world, 7, "Well", 7.0);
}

/// Returns where the first tree, the third and the well of `zone` stand.
#[track_caller]
fn places(journey: &Journey, zone: Option<ZoneId>) -> [f32; 3] {
    ["Tree 1", "Tree 3", "Well"].map(|name| journey.x(one_of(journey, zone, name)))
}

/// Returns what `report` says the author and the player both changed.
fn disagreements(report: &LoadReport) -> Vec<&ReportEntry> {
    let entries = report.entries.iter();
    entries
        .filter(|entry| entry.kind == ReportKind::BothChanged)
        .collect()
}

/// **What an author edited since the save reaches every place**: the level of the game itself,
/// a zone open, and one left as it opens. The player's own changes are kept, and what both
/// changed is told once.
#[test]
fn a_patch_reaches_every_place() {
    let [wood, town] = [WOOD, TOWN].map(zone_of_level);
    let mut journey = in_the_house(&[WOOD, TOWN]);
    for path in [TOWN, WOOD] {
        journey.arrive(path);
    }
    for zone in [None, Some(wood), Some(town)] {
        let tree = one_of(&journey, zone, "Tree 1");
        journey.walk(tree, 10.0);
    }
    journey.leave(TOWN);
    let file = save(&mut journey, Some(HOUSE));
    for path in [HOUSE, WOOD, TOWN] {
        journey.levels.edit(path, patch);
    }

    let mut again = another(&journey);
    let report = try_load(&mut again, &file, Some(HOUSE)).expect("the game loads");

    let kept_and_new = [10.0, 300.0, 7.0];
    for zone in [None, Some(wood)] {
        assert_eq!(places(&again, zone), kept_and_new, "{zone:?}");
    }
    let told = disagreements(&report);
    assert_eq!(told.len(), 2, "the house's and the wood's: {report:?}");
    assert_ne!(told[0].entity, told[1].entity, "{report:?}");
    let ticket = again.open(TOWN);
    again.settle();
    let opened = again.engine.hub().take_outcome(ticket);
    let report = opened.expect("it landed").expect("the town opens");
    assert_eq!(places(&again, Some(town)), kept_and_new);
    assert_eq!(disagreements(&report).len(), 1, "the town's: {report:?}");

    // Told once: a save taken since is over the levels as they are.
    let file = save(&mut again, Some(HOUSE));
    let mut last = another(&again);
    let report = try_load(&mut last, &file, Some(HOUSE)).expect("the game loads");
    assert_eq!(disagreements(&report), Vec::<&ReportEntry>::new());
    assert_same_game(&mut last, &mut again, "saved once patched");
}

/// **A stamp edited since the save reaches a zone open**, the player's own part kept.
#[test]
fn a_stamp_edited_since_the_save_reaches_a_zone_open() {
    let mut journey = Journey::new();
    let root = journey.author_a_turret(FORT);
    journey.arrive(FORT);
    let root = PersistentId::within(zone_of_level(FORT).as_id(), root);
    let turret = &journey.project.turret;
    let [barrel, sight] = [turret.barrel, turret.sight];
    let newer = edited(&turret.record, |world| rename(world, sight, "Mk2"));
    rename(journey.world(), PersistentId::within(root, barrel), "Mine");
    let save = save(&mut journey, None);
    journey.project.write(TURRET, &stamp_bytes(&newer));

    let again = loaded(&journey, &save, None);

    let name = |part| again.engine.name(PersistentId::within(root, part));
    assert_eq!(name(sight).as_deref(), Some("Mk2"));
    assert_eq!(name(barrel).as_deref(), Some("Mine"));
}

/// **A traveller an author adds to a level that is open in the save comes the next time that
/// level opens**, not with the save.
#[test]
fn a_traveller_added_to_an_open_level_comes_as_it_opens_again() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    let save = save(&mut journey, None);
    journey.levels.edit(WOOD, |world| {
        let horse = put(world, 9, "Horse", 9.0);
        make_traveller(world, horse, "horse");
    });

    let mut again = loaded(&journey, &save, None);

    assert!(again.called("Horse").is_empty());
    again.leave(WOOD);
    again.arrive(WOOD);
    let horse = again.the("Horse");
    assert_eq!(again.engine.world.zone_of(horse), None);
}

/// A game in a wood, a tree moved, a town left, and a checkpoint laid there.
fn going_on(journey: &Journey) -> Journey {
    let mut there = another(journey);
    stand(there.world(), "Mine", 0.0);
    for path in [TOWN, WOOD] {
        there.arrive(path);
        let tree = there.the_one_of(zone_of_level(path), "Tree 2");
        there.walk(tree, 50.0);
        if path == TOWN {
            there.leave(TOWN);
        }
    }
    there.lay_a_checkpoint();
    there
}

/// Fails unless `save` is refused over the game `there`, which stays as it was, saying `why`.
#[track_caller]
fn assert_refused(there: &mut Journey, save: &khora_core::scene::SceneFile, why: &str) {
    let before = standing(there);
    let refused = try_load(there, save, None);
    let refused = refused.expect_err("it does not read").to_string();
    assert!(refused.contains(why), "{refused}");
    assert_eq!(standing(there), before);
    // The checkpoint still leads to the moment it was laid.
    let mine = there.the("Mine");
    assert!(there.world().despawn(mine));
    there.leave(WOOD);
    there.go_back();
    assert_eq!(standing(there), before);
}

/// **A game whose zone's level does not read is not loaded**, the level named, and all is as it
/// was: the world, the zones, the checkpoints. The level of a zone left is not asked for.
#[test]
fn a_level_missing_changes_nothing() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN, FORT]);
    for path in [TOWN, FORT] {
        journey.arrive(path);
    }
    journey.leave(TOWN);
    let save = save(&mut journey, None);
    let mut there = going_on(&journey);
    let good = [TOWN, FORT].map(|path| journey.levels.read(path));

    journey.levels.remove(FORT);
    assert_refused(&mut there, &save, &asset(FORT).to_string());
    journey.levels.write(FORT, b"a shopping list".to_vec());
    assert_refused(&mut there, &save, &asset(FORT).to_string());

    journey.levels.write(FORT, good[1].clone());
    journey.levels.remove(TOWN);
    load(&mut there, &save, None);
    let left = Some(ZoneStage::Closed { problem: None });
    assert_eq!(there.stage(zone_of_level(TOWN)), left);
    assert_eq!(there.stage(zone_of_level(FORT)), Some(ZoneStage::Open));
    journey.levels.write(TOWN, good[0].clone());
    there.arrive(TOWN);
}

/// **A game whose zone holds a stamp that does not read is not loaded**, the stamp named, and
/// all is as it was.
#[test]
fn a_stamp_missing_changes_nothing() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.author_a_turret(FORT);
    journey.arrive(FORT);
    let save = save(&mut journey, None);
    let good = journey.project.read(TURRET);
    journey.project.write(TURRET, b"a shopping list");
    let mut there = going_on(&journey);

    assert_refused(&mut there, &save, &asset(TURRET).to_string());

    journey.project.write(TURRET, &good);
    there.engine = Engine::over(&journey.project);
    load(&mut there, &save, None);
    there.the("Barrel");
}
