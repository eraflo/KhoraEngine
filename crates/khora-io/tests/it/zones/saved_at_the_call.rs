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
//! A game saved at the call by the hub that knows its zones, and not filed.

use khora_core::ecs::PersistentId;
use khora_core::scene::{SceneFile, SerializationGoal};

use khora_io::levels::NoLevels;

use super::rig::{zone_of_level, Journey};
use super::saved::{
    assert_same_game, file_of, in_the_house, loaded, one_of, parts, save, start_in_the_house, HOUSE,
};
use crate::stamped_project::{asset, edited, rename, stamp_bytes, TURRET};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Returns the game of `journey`, in its house, saved at the call.
#[track_caller]
fn save_at_the_call(journey: &mut Journey) -> SceneFile {
    let house = file_of(&journey.levels, HOUSE);
    let (hub, stamps) = (journey.engine.hub(), journey.engine.library());
    let goal = SerializationGoal::EditorInterchange;
    let level = Some((asset(HOUSE), &house));
    let saved = hub.save_game(&mut journey.engine.world, level, goal, &NoLevels, &*stamps);
    let (file, left_out) = saved.unwrap_or_else(|error| panic!("the game is saved: {error}"));
    assert_eq!(left_out, []);
    file
}

/// **A game saved at the call holds its zones as one filed does**, the zone open and the one
/// left, whose sheet is written then if it was not.
#[test]
fn a_game_saved_at_the_call_holds_its_zones() {
    let [wood, town] = [WOOD, TOWN].map(zone_of_level);
    for sheets_wait in [false, true] {
        let context = format!("sheets wait: {sheets_wait}");
        let mut journey = in_the_house(&[WOOD, TOWN]);
        journey.sheets_wait = sheets_wait;
        for path in [TOWN, WOOD] {
            journey.arrive(path);
            let tree = one_of(&journey, Some(zone_of_level(path)), "Tree 1");
            journey.walk(tree, 10.0);
        }
        journey.leave(TOWN);

        let file = save_at_the_call(&mut journey);

        let zones: Vec<_> = (parts(&file).zones.iter())
            .map(|saved| (saved.zone, saved.is_open))
            .collect();
        assert_eq!(zones, [(wood, true), (town, false)], "{context}");
        let mut again = loaded(&journey, &file, Some(HOUSE));
        assert_same_game(&mut again, &mut journey, &context);
        again.arrive(TOWN);
        let tree = one_of(&again, Some(town), "Tree 1");
        assert_eq!(again.x(tree), 10.0, "{context}");
    }
}

/// **A stamp edited while the game runs is not the player's doing**, saved at the call as filed:
/// the imprints of the world are told from the stamp they were laid from.
#[test]
fn a_stamp_edited_before_a_save_is_not_the_players_doing() {
    type Save = fn(&mut Journey) -> SceneFile;
    let ways: [(&str, Save); 2] = [
        ("filed", |journey| save(journey, Some(HOUSE))),
        ("at the call", save_at_the_call),
    ];
    for (way, save) in ways {
        let mut journey = Journey::new();
        journey.levels.author(HOUSE, |_| {});
        let root = journey.author_a_turret(WOOD);
        start_in_the_house(&mut journey);
        journey.arrive(WOOD);
        let sight = journey.project.turret.sight;
        let newer = edited(&journey.project.turret.record, |world| {
            rename(world, sight, "Mk2");
        });
        // Written, and not followed yet: the turret of the world is of the stamp before.
        journey.project.write(TURRET, &stamp_bytes(&newer));

        let file = save(&mut journey);

        let again = loaded(&journey, &file, Some(HOUSE));
        let root = PersistentId::within(zone_of_level(WOOD).as_id(), root);
        let name = again.engine.name(PersistentId::within(root, sight));
        assert_eq!(name.as_deref(), Some("Mk2"), "{way}");
    }
}
