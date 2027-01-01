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

//! Lists a player changed, over a level whose author changed them too.

use khora_core::merge::Counter;

use super::*;
use crate::scene::sheet::tests::lists::{item, SheetBag, SheetItem};
use crate::scene::{MsgPackEncoding, SceneEncoding, TextEncoding};

/// Returns the house, its entity 1 holding items called `names`, each of as many kills.
fn house(items: &[(&str, i64)]) -> SceneRecord {
    let items = items.iter().map(|(name, kills)| SheetItem {
        kills: Counter(*kills),
        ..item(name)
    });
    let items = items.collect();
    level(|world| {
        let bag = SheetBag {
            items,
            ..SheetBag::default()
        };
        place(world, 1, bag);
    })
}

/// A file may leave out the names of types, which say what a value is counted by.
#[test]
fn a_patched_list_reaches_a_save_of_any_encoding() {
    let below = house(&[("sword", 5), ("potion", 0)]);
    let played = opened(&house(&[("sword", 8), ("bow", 1)]));
    let save = capture_save(&played, asset(HOUSE), &below, &NoStamps).expect("it is captured");
    let patched = house(&[("sword", 7), ("shield", 0), ("potion", 0)]);
    let encodings: [&dyn SceneEncoding; 3] = [&CompactEncoding, &TextEncoding, &MsgPackEncoding];
    for (of_save, of_level) in encodings
        .into_iter()
        .flat_map(|a| encodings.map(|b| (a, b)))
    {
        let said = format!("{} over {}", of_save.id(), of_level.id());
        let mut file = SaveFile::default();
        file.level = Some(asset(HOUSE));
        let own = write_save_file(&save, of_save).expect("the sheet is written");
        file.set_sheet(SheetKey::Game, own);
        let level = write_scene_file(&patched, of_level).expect("the level is written");

        let mut world = World::new();
        let over = Some((asset(HOUSE), &level));
        let read = prepare_over(&mut world, &file.to_file(), over, &Levels::new());
        let (prepared, report, _) = read.expect("the game reads");
        land(prepared, &mut world);

        assert_eq!(report, [], "{said}");
        let bag = world.get::<SheetBag>(at(&world, 1)).expect("it holds one");
        let held = bag
            .items
            .iter()
            .map(|item| (item.name.as_str(), item.kills.0));
        let expected = [("sword", 10), ("shield", 0), ("bow", 1)];
        assert!(held.eq(expected), "{said}: {:?}", bag.items);
    }
}
