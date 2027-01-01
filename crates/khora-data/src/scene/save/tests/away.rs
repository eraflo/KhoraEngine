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

//! What left the level it came from, in a saved game: as that level had it, each in a part of
//! its own.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::super::{write_game, GameToSave};
use super::*;
use crate::scene::record::{EntityRef, Record};
use crate::scene::{Away, ImprintRecord, NoLevels, PageRecord, SceneFileReadError};

/// Returns the part keeping what `record` holds of the house, away from it.
fn of_the_house(record: &SceneRecord) -> Away {
    Away {
        home: None,
        level: asset(HOUSE),
        ids: record.entities.iter().copied().collect(),
        record: file(record),
    }
}

/// Returns a tree, `n`, as its level has it.
fn tree(n: u64) -> SceneRecord {
    level(|world| {
        put(world, n, &format!("Tree {n}"), n as f32);
    })
}

/// Returns a saved game that keeps two parts: a tree of the house, and one of the wood of zone 3.
fn keeping_two() -> SaveFile {
    let of_the_wood = Away {
        home: Some(zone(3)),
        level: asset(WOOD),
        ..of_the_house(&tree(2))
    };
    let mut save = a_save();
    save.away = vec![
        Arc::new(of_the_house(&tree(3))),
        Arc::new(of_the_wood.clone()),
    ];
    save.zones[1].guests = vec![id(3), id(2)];
    save
}

/// **Who left its level is read back as it was written**: from which zone, of which level, as
/// that level had it, in the order kept; and whom each zone has as guests.
#[test]
fn who_left_its_level_is_read_as_it_was_written() {
    let save = keeping_two();

    let file = save.to_file();

    let read = SaveFile::read(&file).expect("it reads");
    assert_eq!(read.away.len(), save.away.len());
    assert!(read == save, "{:?}", read.away);
    assert!(
        read.to_file().to_bytes() == file.to_bytes(),
        "the same file"
    );
}

/// **A byte changed in what is kept of who left names that part**, and nothing is loaded.
#[test]
fn a_damaged_part_of_who_left_is_named() {
    let save = keeping_two();
    let file = save.to_file();
    for (number, away) in (0..).zip(&save.away) {
        let kept = away.record.to_bytes();
        let mut windows = file.payload.windows(kept.len());
        let start = windows.position(|window| window == kept);
        let start = start.unwrap_or_else(|| panic!("number {number} is in the file"));
        for at in [start, start + kept.len() / 2, start + kept.len() - 1] {
            let mut damaged = file.clone();
            damaged.payload[at] ^= 0x10;

            let key = SheetKey::Away(number);
            let named = Err(SceneFileReadError::Damaged(Some(key)));
            assert_eq!(SaveFile::read(&damaged), named, "{key}, byte {at}");
            let mut world = World::new();
            assert!(prepare(&mut world, &damaged).is_err());
            assert_eq!(world.entity_count(), 0);
        }
    }
}

/// **What is kept of who left is told by its number**, apart from any sheet.
#[test]
fn each_part_of_who_left_is_told_apart() {
    let parts = [SheetKey::Game, SheetKey::Away(0), SheetKey::Away(1)];

    let told: BTreeSet<String> = parts.iter().map(SheetKey::to_string).collect();

    assert_eq!(told.len(), parts.len(), "{told:?}");
}

/// Returns the save of the game [`a_save`] holds, the house's third tree taken to zone 1, and
/// zone 1's second tree to the game.
fn with_trees_moved() -> SaveFile {
    let mut world = World::new();
    let read = prepare(&mut world, &a_save().to_file());
    let (prepared, _, zones) = read.expect("it reads");
    land(prepared, &mut world);
    let of_the_zone = PersistentId::within(zone(1).as_id(), id(2));
    for (known, to) in [(id(3), Some(zone(1))), (of_the_zone, None)] {
        let tree = world.entity_with_id(known).expect("a tree");
        assert!(world.move_to_zone(tree, to));
    }
    let house = file(&trees());
    let game = GameToSave {
        world: &world.photo(),
        level: Some((asset(HOUSE), &house)),
        zones: &zones,
        levels: &NoLevels,
    };
    let (file, _) = write_game(game, &CompactEncoding, &NoStamps).expect("written");
    SaveFile::read(&file).expect("it reads")
}

/// **A game keeps those that left their level**, the game's own and a zone's, by where that level
/// is; and a zone tells who came to it.
#[test]
fn a_game_saved_keeps_who_left_its_level() {
    let save = with_trees_moved();

    let kept = |home: Option<ZoneId>, level: &str| -> BTreeSet<PersistentId> {
        let of = |one: &&Arc<Away>| (one.home, one.level) == (home, asset(level));
        let ids = save.away.iter().filter(of).flat_map(|one| &one.ids);
        ids.copied().collect()
    };
    assert_eq!(kept(None, HOUSE), [id(3)].into());
    let of_the_zone = PersistentId::within(zone(1).as_id(), id(2));
    assert_eq!(kept(Some(zone(1)), WOOD), [of_the_zone].into());
    let guests = |saved: &&SavedZone| saved.zone == zone(1) && saved.guests.contains(&id(3));
    assert!(save.zones.iter().any(|saved| guests(&saved)));
}

/// Loads `save` over a house whose third tree stands at 300 since; `None` if it is refused.
fn over_a_house_edited(save: &SaveFile) -> Option<World> {
    let house = file(&edited(&trees(), |world| {
        let tree = at(world, 3);
        assert!(world.set_component(tree, placed(300.0)));
    }));
    let mut world = World::new();
    let level = Some((asset(HOUSE), &house));
    let read = prepare_over(&mut world, &save.to_file(), level, &Levels::new());
    let (prepared, _, _) = read.ok()?;
    prepared.commit(&mut world, Identity::Keep);
    Some(world)
}

/// Returns where the third tree of the house stands in zone 1 of `world`.
#[track_caller]
fn moved_tree(world: &World) -> f32 {
    let tree = world.entity_with_id(id(3)).expect("it is there");
    assert_eq!(world.zone_of(tree), Some(zone(1)));
    let place = world.get::<Transform>(tree).expect("placed");
    place.translation.x
}

/// Returns a record of `hung`, each entity under the one beside it.
fn hanging(hung: &[(u64, u64)]) -> SceneRecord {
    let entities: Vec<PersistentId> = hung.iter().map(|(one, _)| id(*one)).collect();
    let parent = |(_, above): &(u64, u64)| Record::Newtype {
        name: "SerializableParent".to_owned(),
        value: Box::new(Record::Entity(EntityRef::Id(id(*above)))),
    };
    SceneRecord {
        pages: vec![PageRecord {
            components: vec!["Parent".to_owned()],
            columns: vec![hung.iter().map(|it| parent(it).into()).collect()],
            rows: entities.clone(),
        }],
        entities,
        ..SceneRecord::default()
    }
}

/// How what is kept of the house's third tree is made what no engine wrote.
type Forge = fn(&mut Away);

/// Those that say nothing of the tree: it stays as the zone's sheet draws it, at 3.
const MUTE: [(&str, Forge); 5] = [
    ("no scene at all", |away| {
        away.record.payload = vec![0xFF; 64]
    }),
    ("a sheet, not a scene", |away| {
        away.record = sheet(None, 9.0, 3);
    }),
    ("a record without the tree", |away| {
        away.record = file(&SceneRecord::default());
    }),
    ("no one", |away| away.ids.clear()),
    ("an imprint of a stamp nobody has", |away| {
        let imprint = ImprintRecord {
            root: id(3),
            stamp: asset("stamps/none.kstamp"),
            sheet: Default::default(),
        };
        away.record = file(&SceneRecord {
            imprints: vec![imprint],
            ..SceneRecord::default()
        });
    }),
];

/// Those that say more than there is, whatever comes of the tree's place.
const TALKATIVE: [(&str, Forge); 6] = [
    ("an entity under itself", |away| {
        away.record = file(&hanging(&[(3, 3)]));
    }),
    ("two entities under each other", |away| {
        away.record = file(&hanging(&[(3, 4), (4, 3)]));
        away.ids.insert(id(4));
    }),
    ("entities its record lacks", |away| {
        away.ids.extend([id(1), id(102), id(9_999)]);
    }),
    ("a zone nobody opened", |away| away.home = Some(zone(77))),
    ("a level nobody has", |away| away.level = asset("none")),
    ("the zone the tree is in", |away| away.home = Some(zone(1))),
];

/// **What is kept of who left may say anything**: the load is refused, or the entity is there
/// once, where the player put it; never a panic.
#[test]
fn hostile_away_parts() {
    let sound = with_trees_moved();
    let world = over_a_house_edited(&sound).expect("the one they are made of loads");
    assert_eq!(moved_tree(&world), 300.0, "caught up");
    let of_the_house = |one: &Arc<Away>| one.home.is_none();
    let place = sound.away.iter().position(of_the_house).expect("kept");
    let forged = |forge: Forge| {
        let mut save = sound.clone();
        let mut away = Away::clone(&save.away[place]);
        forge(&mut away);
        save.away[place] = Arc::new(away);
        save
    };
    for (what, forge) in MUTE {
        if let Some(world) = over_a_house_edited(&forged(forge)) {
            assert_eq!(moved_tree(&world), 3.0, "{what}");
            assert_eq!(world.entity_count(), 12, "{what}");
        }
    }
    for (what, forge) in TALKATIVE {
        if let Some(world) = over_a_house_edited(&forged(forge)) {
            let x = moved_tree(&world);
            assert!([3.0, 300.0].contains(&x), "{what}: {x}");
            assert_eq!(world.entity_count(), 12, "{what}");
        }
    }
    let mut twice = sound.clone();
    twice.away.push(Arc::clone(&sound.away[place]));
    if let Some(world) = over_a_house_edited(&twice) {
        assert_eq!(moved_tree(&world), 300.0, "kept twice");
        assert_eq!(world.entity_count(), 12, "kept twice");
    }
}
