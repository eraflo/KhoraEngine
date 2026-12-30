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

//! Saving a game that goes on: nothing of it changes, and what is left is copied as it is.

use std::path::Path;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::event::Channel;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::sync::LockExt;
use khora_data::scene::saving::{GameSaveRequest, GameSaving};
use khora_data::scene::SheetKey;
use khora_io::game_saves::{install_game_saving, GameSaveHub};
use khora_io::levels::LevelSource;
use khora_io::zones::ZoneStage;

use super::references::aim_at;
use super::rig::{make_traveller, stand, zone_of_level, Files, Journey};
use super::saved::{
    another, assert_written, file_load_reading, file_save, in_the_house, load, loaded, on_disk,
    parts, save, saves_of, standing, HOUSE,
};
use crate::stamped_project::asset;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// A game in its house and in a wood, a town left that it holds the key of, a player going along
/// who is aboard a tree of the wood.
fn on_the_road(sheets_wait: bool) -> Journey {
    let mut journey = in_the_house(&[WOOD, TOWN, CAVE]);
    journey.sheets_wait = sheets_wait;
    let key = stand(journey.world(), "Key", 0.0);
    journey.arrive(TOWN);
    let door = journey.the_one_of(zone_of_level(TOWN), "Tree 1");
    journey.walk(door, 10.0);
    aim_at(journey.world(), key, door);
    journey.leave(TOWN);
    journey.arrive(WOOD);
    let player = stand(journey.world(), "Player", 0.0);
    make_traveller(journey.world(), player, "player");
    let tree = journey.the_one_of(zone_of_level(WOOD), "Tree 1");
    assert!(journey.world().set_parent(player, Some(tree)));
    journey.settle();
    journey
}

/// Returns the entities of `journey`, by their ids, and the zone of each.
fn ids(journey: &Journey) -> Vec<(EntityId, Option<ZoneId>)> {
    let world = &journey.engine.world;
    let all = world.iter_entities();
    all.map(|one| (one, world.zone_of(one))).collect()
}

/// **A save changes nothing in the game**: who is there, under which id and in which zone, who
/// sleeps, the travellers, the zones. The file holds the moment it was filed, though play went
/// on before it was written.
#[test]
fn a_save_changes_nothing_in_the_game() {
    for sheets_wait in [false, true] {
        let context = format!("sheets wait: {sheets_wait}");
        let mut journey = on_the_road(sheets_wait);
        let folder = tempfile::tempdir().expect("a temporary folder");
        let saves = saves_of(&journey);
        let before = (standing(&mut journey), ids(&journey));
        let paths = ["first.ksave", "then.ksave"].map(|name| folder.path().join(name));

        let first = file_save(&mut journey, &saves, &paths[0], Some(HOUSE), GOAL);
        let filed = (standing(&mut journey), ids(&journey));
        assert_eq!(filed, before, "{context}: filed");
        saves.finish();
        assert_written(saves.take_outcome(first));
        let written = (standing(&mut journey), ids(&journey));
        assert_eq!(written, before, "{context}: written");

        let then = file_save(&mut journey, &saves, &paths[1], Some(HOUSE), GOAL);
        let tree = journey.the_one_of(zone_of_level(WOOD), "Tree 2");
        assert!(journey.world().despawn(tree));
        journey.leave(WOOD);
        for path in [TOWN, CAVE] {
            journey.arrive(path);
        }
        let door = journey.the_one_of(zone_of_level(TOWN), "Tree 1");
        journey.walk(door, 99.0);
        saves.finish();
        assert_written(saves.take_outcome(then));

        let ((everyone, zones, active, _), _) = before;
        for path in &paths {
            let mut again = loaded(&journey, &on_disk(path), Some(HOUSE));
            let (seen, there, on, _) = standing(&mut again);
            assert_eq!(seen, everyone, "{context}: {}", path.display());
            assert_eq!((there, on), (zones.clone(), active), "{context}");
            again.arrive(TOWN);
            let door = again.the_one_of(zone_of_level(TOWN), "Tree 1");
            assert_eq!(again.x(door), 10.0, "{context}");
        }
    }
}

/// The levels' files, and which were read.
struct Counting {
    files: Arc<Files>,
    read: Mutex<Vec<AssetUUID>>,
}

impl LevelSource for Counting {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        self.read.lock_recovered().push(id);
        self.files.level(id)
    }
}

/// Returns the bytes of what the save `file` holds of the town.
#[track_caller]
fn town_in(file: &SceneFile) -> Vec<u8> {
    let save = parts(file);
    let sheet = save.sheet(SheetKey::Zone(zone_of_level(TOWN)));
    sheet.expect("the town is in it").to_bytes()
}

/// **What was done in a zone left is copied, the same bytes save after save**, after a load
/// too; its level is not read before it opens again.
#[test]
fn a_sheet_not_opened_is_copied_as_bytes() {
    for sheets_wait in [false, true] {
        let mut journey = on_the_road(sheets_wait);
        let first = save(&mut journey, Some(HOUSE));
        let tree = journey.the_one_of(zone_of_level(WOOD), "Tree 3");
        journey.walk(tree, 30.0);
        let second = save(&mut journey, Some(HOUSE));
        assert!(town_in(&second) == town_in(&first), "the same bytes");

        let mut again = another(&journey);
        let counting = Arc::new(Counting {
            files: Arc::clone(&journey.levels),
            read: Mutex::default(),
        });
        let ticket = file_load_reading(&mut again, &second, Some(HOUSE), counting.clone());
        again.settle();
        again.engine.assert_landed(ticket);
        let third = save(&mut again, Some(HOUSE));

        assert!(town_in(&third) == town_in(&first), "after a load too");
        let read = counting.read.lock_recovered().clone();
        let is_read = [WOOD, TOWN].map(|path| read.contains(&asset(path)));
        assert_eq!(is_read, [true, false], "that of the zone open alone");
        again.arrive(TOWN);
        let door = again.the_one_of(zone_of_level(TOWN), "Tree 1");
        assert_eq!(again.x(door), 10.0);
    }
}

/// **A zone being opened as the game is saved is not in the save**, nobody having been there;
/// one left before is in it as it was left.
#[test]
fn a_zone_opening_as_the_game_is_saved() {
    let [wood, town] = [WOOD, TOWN].map(zone_of_level);
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        journey.sheets_wait = sheets_wait;
        journey.arrive(TOWN);
        let tree = journey.the("Tree 1");
        journey.walk(tree, 10.0);
        journey.leave(TOWN);
        let tickets = [WOOD, TOWN].map(|path| journey.open(path));

        let save = save(&mut journey, None);

        let zones: Vec<_> = (parts(&save).zones.iter())
            .map(|saved| (saved.zone, saved.is_open))
            .collect();
        assert_eq!(zones, [(town, false)]);
        let mut again = loaded(&journey, &save, None);
        assert_eq!(again.stage(wood), None);
        let left = Some(ZoneStage::Closed { problem: None });
        assert_eq!(again.stage(town), left);
        assert_eq!(again.engine.world.entity_count(), 0);
        again.arrive(TOWN);
        assert_eq!(again.x(again.the("Tree 1")), 10.0);
        // The game went on, and both openings landed.
        journey.settle();
        for ticket in tickets {
            journey.engine.assert_landed(ticket);
        }
        assert_eq!(journey.x(journey.the_one_of(town, "Tree 1")), 10.0);
    }
}

/// Writes the saves `journey` filed, as one run of the `loading` family does.
fn run_the_saves(journey: &Journey) {
    let held = &journey.engine.runtime.resources;
    let requests = held.get::<Channel<GameSaveRequest>>().expect("installed");
    let saving = held.get::<Arc<dyn GameSaving>>().expect("installed");
    for request in requests.drain() {
        saving.save(request);
    }
}

/// **An engine that has zones and game saves saves the zones**, told nothing more.
#[test]
fn an_engine_that_saves_games_saves_its_zones() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    install_game_saving(&mut journey.engine.runtime);
    let held = journey.engine.runtime.resources.get::<Arc<GameSaveHub>>();
    let saves = held.cloned().expect("installed");
    for path in [TOWN, WOOD] {
        journey.arrive(path);
        let tree = journey.the_one_of(zone_of_level(path), "Tree 1");
        journey.walk(tree, 10.0);
        if path == TOWN {
            journey.leave(TOWN);
        }
    }
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path: &Path = &folder.path().join("slot.ksave");
    let ticket = file_save(&mut journey, &saves, path, None, GOAL);

    run_the_saves(&journey);

    assert_written(saves.take_outcome(ticket));
    let mut again = another(&journey);
    load(&mut again, &on_disk(path), None);
    assert_eq!(again.states(), journey.states());
    assert_eq!(again.x(again.the("Tree 1")), 10.0);
    again.arrive(TOWN);
    let tree = again.the_one_of(zone_of_level(TOWN), "Tree 1");
    assert_eq!(again.x(tree), 10.0);
}
