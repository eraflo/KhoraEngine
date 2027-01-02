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

//! A game with zones, written from a photo and read back in another world.

use std::sync::Arc;

use super::super::{write_game, GameToSave, OpenZone};
use super::*;
use crate::scene::{LoadFailure, NoLevels, ZoneSheet};

/// A running game: its world, and its zones.
#[derive(Default)]
struct Game {
    world: World,
    zones: GameZones,
}

impl Game {
    /// Returns the game [`a_save`] holds.
    #[track_caller]
    fn read(save: &SaveFile) -> Self {
        let mut world = World::new();
        let read = prepare(&mut world, &save.to_file());
        let (prepared, said, zones) = read.unwrap_or_else(|why| panic!("it reads: {why:?}"));
        assert_eq!(said, []);
        land(prepared, &mut world);
        Self { world, zones }
    }

    /// Returns the file this game is saved to, over the house.
    #[track_caller]
    fn saved(&mut self) -> SceneFile {
        let (house, photo) = (file(&trees()), self.world.photo());
        let game = GameToSave {
            world: &photo,
            level: Some((asset(HOUSE), &house)),
            zones: &self.zones,
            levels: &NoLevels,
        };
        let (file, left_out) = write_game(game, &CompactEncoding, &NoStamps).expect("written");
        assert_eq!(left_out, []);
        file
    }
}

/// Fails unless `world` holds what [`a_save`] has open: the house, zone 1 and zone 2.
#[track_caller]
fn assert_there(world: &World) {
    let places: [(Option<ZoneId>, f32); 3] =
        [(None, 10.0), (Some(zone(1)), 11.0), (Some(zone(2)), 12.0)];
    for (zone, x) in places {
        let found = ["Tree 1", "Tree 2", "Tree 3", "Made"].map(|name| x_of(world, zone, name));
        assert_eq!(found, [x, 2.0, 3.0, x], "{zone:?}");
    }
    assert_eq!(world.entity_count(), 12);
}

/// **A game read lands at once, each part in its zone**, and gives back its zones: those open
/// in their order, those left with their sheet, written already.
#[test]
fn a_game_read_lands_each_part_in_its_zone() {
    let save = a_save();

    let game = Game::read(&save);

    assert_there(&game.world);
    assert_eq!(game.world.active_zone(), Some(zone(1)));
    let open = game.zones.open.iter();
    let open: Vec<_> = open.map(|open| (open.zone, open.level)).collect();
    assert_eq!(open, [(zone(2), asset(WOOD)), (zone(1), asset(WOOD))]);
    let left: Vec<ZoneId> = game.zones.closed.keys().copied().collect();
    assert_eq!(left, [zone(3)]);
    let sheet = &game.zones.closed[&zone(3)];
    assert_eq!((sheet.level(), sheet.is_written()), (asset(WOOD), true));
}

/// **A game is written and read back the same**, its world left as it was, and the sheet of a
/// zone left copied.
#[test]
fn a_game_written_is_read_back_the_same() {
    let first = a_save();
    let mut game = Game::read(&first);

    let file = game.saved();

    assert_there(&game.world);
    let read = SaveFile::read(&file).expect("it reads");
    assert_eq!((read.level, read.active), (first.level, first.active));
    let listed = |save: &SaveFile| -> Vec<(ZoneId, bool)> {
        let zones = save.zones.iter();
        zones.map(|one| (one.zone, one.is_open)).collect()
    };
    assert_eq!(listed(&read), listed(&first));
    let left = SheetKey::Zone(zone(3));
    let [then, now] = [&first, &read].map(|save| save.sheet(left).expect("it is there"));
    assert!(then.to_bytes() == now.to_bytes(), "copied as it is");
    let again = Game::read(&read);
    assert_there(&again.world);
}

/// **A zone open is saved over the file it was opened from**, not over the one on the disk.
#[test]
fn a_zone_open_is_saved_over_the_file_it_was_opened_from() {
    let mut game = Game::read(&a_save());
    let dug = edited(&trees(), |world| {
        let tree = at(world, 2);
        assert!(world.set_component(tree, placed(50.0)));
    });
    // As if zone 1 had been opened from a level whose second tree stood elsewhere: the one
    // there now is then the player's doing.
    let open = &mut game.zones.open[1];
    *open = OpenZone {
        file: Arc::new(file(&dug)),
        ..open.clone()
    };

    let read = SaveFile::read(&game.saved()).expect("it reads");

    let mut world = World::new();
    let house = file(&trees());
    let mut levels = Levels::new();
    levels.0.insert(asset(WOOD), file(&dug).to_bytes());
    let level = Some((asset(HOUSE), &house));
    let prepared = prepare_over(&mut world, &read.to_file(), level, &levels);
    let (prepared, _, _) = prepared.expect("it reads");
    land(prepared, &mut world);
    let seconds = [1, 2].map(|n| x_of(&world, Some(zone(n)), "Tree 2"));
    assert_eq!(seconds, [2.0, 50.0], "the player's, then the author's");
}

/// **A game is refused over another level than its own**, and one whose zone's level is not
/// there is refused by the name of that level.
#[test]
fn a_game_over_what_is_not_there_is_refused() {
    let save = a_save().to_file();
    let house = file(&trees());
    let mut world = World::new();
    let none = Levels(BTreeMap::new());

    let level = Some((asset(WOOD), &house));
    let refused = prepare_over(&mut world, &save, level, &Levels::new());
    let expected = SceneLoadError::OtherLevel {
        saved: Some(asset(HOUSE)),
        loaded: Some(asset(WOOD)),
    };
    assert_eq!(refused.err(), Some(expected));

    let level = Some((asset(HOUSE), &house));
    let refused = prepare_over(&mut world, &save, level, &none).err();
    let Some(SceneLoadError::Load(LoadFailure { message, .. })) = refused else {
        panic!("the level is not there: {refused:?}");
    };
    assert!(message.contains(&asset(WOOD).to_string()), "{message}");
    assert_eq!(world.entity_count(), 0);
}

/// **What a zone left keeps is found in a sheet read back**: the zone opens over it.
#[test]
fn a_sheet_read_back_is_the_one_written() {
    let game = Game::read(&a_save());

    let sheet: &ZoneSheet = &game.zones.closed[&zone(3)];

    assert_eq!(sheet.write(), Ok(()), "nothing is left to write");
    assert_eq!((sheet.problem(), sheet.left_out()), (None, vec![]));
}
