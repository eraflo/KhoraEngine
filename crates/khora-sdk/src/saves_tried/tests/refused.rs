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

//! A save the game cannot load is refused, with why; a game that cannot open answers nothing.

use khora_core::ecs::ZoneId;
use khora_io::asset::signing::PackKey;

use super::{carry, level, open, stand, try_save, Game, Today, TriedSave, Version};
use super::{GOAL, HOUSE, TOWN, WOOD};
use crate::SceneFile;

/// Returns the version with one tree in its house.
fn a_house() -> Version {
    Version::default().with_level(HOUSE, &[(1, "Tree", 1.0)])
}

/// Returns a save of `version` that loads clean.
fn clean(version: &Version) -> SceneFile {
    let mut game = version.at_home();
    stand(&mut game, "Stone", 3.0);
    version.save(&mut game)
}

/// Returns why `tried` is refused.
#[track_caller]
fn why_refused(tried: &TriedSave) -> &str {
    let why = tried.refused.as_deref();
    why.unwrap_or_else(|| panic!("it cannot be played: {tried:?}"))
}

/// **A save that cannot be read is refused**: one cut short, and one that is not there.
#[test]
fn a_save_that_cannot_be_read_is_refused() {
    let version = a_house();
    let today = Today::pack("trial-unreadable", &version);
    let half = clean(&version).to_bytes();
    let path = today.folder().join("torn.ksave");
    std::fs::write(&path, &half[..half.len() / 2]).expect("written");

    for path in [path, today.folder().join("gone.ksave")] {
        let tried = today.answer::<Game>(&path);

        assert!(!why_refused(&tried).is_empty());
        assert_eq!(Some(tried.name.as_ref()), path.file_name());
    }
}

/// **A save over a level that is gone is refused**, the level named.
#[test]
fn a_save_over_a_level_that_is_gone_is_refused() {
    let town = Version::default().with_level(TOWN, &[(1, "Tree", 1.0)]);
    let file = SceneFile::from_bytes(&town.levels[0].1).expect("the level parses");
    let mut game = town.world();
    stand(&mut game, "Stone", 3.0);
    let gone = game.save_game(level(TOWN), &file, GOAL);
    let gone = gone.expect("the game saves");

    let tried = Today::pack("trial-level-gone", &a_house()).says_of(&gone);

    let refused = why_refused(&tried);
    assert!(refused.contains(&level(TOWN).to_string()), "{refused}");
}

/// **A save whose zone left does not open is refused**, that zone's level named; its other zones
/// are still opened.
#[test]
fn a_save_whose_zone_left_does_not_open_is_refused() {
    let old = a_house()
        .with_level(WOOD, &[(7, "Oak", 1.0)])
        .with_level(TOWN, &[(8, "Well", 1.0)]);
    let mut game = old.at_home();
    for (path, name) in [(WOOD, "Oak"), (TOWN, "Well")] {
        open(&mut game, path);
        carry(&mut game, name, 10.0);
        assert!(game.close_zone(ZoneId::of_level(level(path))));
    }
    let save = old.save(&mut game);
    // Each of the two in turn, since one is opened before the other.
    for (gone, there, thing) in [
        (WOOD, TOWN, (8, "Well", 2.0)),
        (TOWN, WOOD, (7, "Oak", 2.0)),
    ] {
        let patched = a_house().with_level(there, &[thing]);
        let loaded = patched
            .world()
            .load_game(&save, level(HOUSE), &patched.house());
        assert!(loaded.expect("the game itself loads").is_clean());

        let tried = Today::pack("trial-zone-gone", &patched).says_of(&save);

        let refused = why_refused(&tried);
        assert!(refused.contains(&level(gone).to_string()), "{refused}");
        assert_eq!(tried.conflicts.len(), 1, "{there}: {tried:?}");
    }
}

/// **A game that cannot open answers nothing**, and fails: its pack is sealed by another key, or
/// it has none.
#[test]
fn a_game_that_cannot_open_answers_nothing() {
    let version = a_house();
    let today = Today::pack("trial-seal", &version);
    let save = today.keep("slot.ksave", &clean(&version));
    let (its_own, another) = (today.game.pack_key(), PackKey([7; 32]));
    for (exe_dir, key) in [(&today.exe_dir, another), (&today.folder(), its_own)] {
        let mut out = Vec::new();

        let tried = try_save::<Game>(exe_dir, Some(key), &save, &mut out);

        assert!(tried.is_err(), "{}", exe_dir.display());
        let text = String::from_utf8(out).expect("the answer is text");
        assert_eq!(text.lines().find_map(TriedSave::read), None, "{text}");
    }
}
