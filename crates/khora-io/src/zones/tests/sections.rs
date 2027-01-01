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

//! The sections of a game, wherever it is saved, loaded, gone back to or started over.

use khora_data::scene::{GameToOpen, SaveError, StampRevisions};

use super::*;
use crate::checkpoints::CheckpointConfig;
use crate::fs::former_of;
use crate::serialization::SerializationServiceError;

/// Sections no build registers, as a mod taken off left them.
fn of_a_mod() -> (String, Vec<u8>) {
    let bytes = vec![0xC1, 0x00, 0xFF, 0x7F, 0x80];
    ("tests/io/of_a_mod".to_owned(), bytes)
}

/// Returns `file` with the section of [`of_a_mod`] in it.
fn with_a_mod(file: &SceneFile) -> SceneFile {
    let (name, bytes) = of_a_mod();
    with_sections(file, |sections| {
        sections.insert(name, bytes);
    })
}

/// Returns the bytes `file` holds of the section of [`of_a_mod`].
#[track_caller]
fn mod_in(file: &SceneFile) -> Option<Vec<u8>> {
    parts(file).sections.remove(&of_a_mod().0)
}

/// **What a game keeps outside its world is saved as it was when filed**, and found again, in
/// another run and in this one, loaded off the frame or at the call.
#[test]
fn a_section_is_found_again() {
    let mut play = Play::new();
    play.walk(1.0);
    play.tell(1, 60.5);
    let ticket = play.file_save();
    play.walk(2.0);
    play.tell(2, 90.0);
    let filed = play.written(ticket);
    let at_the_call = play.saved();
    play.walk(3.0);
    play.tell(3, 120.0);

    for is_filed in [true, false] {
        let mut again = Play::new();
        for game in [&mut again, &mut play] {
            let held = game.slot::<Quests>();
            game.load(&filed, is_filed);
            game.assert_told(1, 60.5);
            assert_eq!(game.x(), 1.0);
            game.load(&at_the_call, is_filed);
            game.assert_told(2, 90.0);
            assert_eq!(game.x(), 2.0);
            // Whoever holds it sees what was loaded.
            assert_eq!(*held.read().expect("sound"), Quests::at(2));
            assert!(Arc::ptr_eq(&held, &game.slot::<Quests>()));
        }
    }
    play.assert_told(2, 90.0);
}

/// **A return puts the sections back as they were laid**, as often as it is done, that of a game
/// loaded since too; what is kept is as it became.
#[test]
fn a_section_goes_back_with_the_checkpoint() {
    let mut play = Play::new();
    play.tell(3, 30.0);
    let other = play.saved();
    play.tell(1, 10.0);
    play.lay();
    for stage in [5, 6] {
        play.tell(stage, 50.0);
        play.go_back();
        play.assert_told(1, 10.0);
    }

    for is_filed in [true, false] {
        play.load(&other, is_filed);
        play.assert_told(3, 30.0);
        play.go_back();
        play.assert_told(1, 10.0);
    }

    play.tell(2, 20.0);
    play.lay();
    play.tell(4, 40.0);
    assert!(play.checkpoints().keep(&mut play.world));
    play.assert_told(4, 40.0);
    play.go_back();
    play.assert_told(1, 10.0);
}

/// **A checkpoint no engine runs puts the sections back at the call.**
#[test]
fn a_checkpoint_at_the_call_puts_the_sections_back() {
    let mut play = Play::new();
    let zones = Arc::clone(play.loads().zones());
    let checkpoints = CheckpointHub::new(CheckpointConfig::default(), None).with_zones(zones);
    play.tell(1, 10.0);
    checkpoints.lay(&mut play.world).expect("none is laid");
    play.tell(2, 20.0);

    assert!(checkpoints.go_back(&mut play.world));

    play.assert_told(1, 10.0);
}

/// **A section no build registers is written again as it was**, save after save, and gone back
/// to; a new game forgets it.
#[test]
fn a_section_of_a_removed_system_is_kept() {
    let bytes = Some(of_a_mod().1);
    for is_filed in [true, false] {
        let mut play = Play::new();
        play.tell(1, 10.0);
        let plain = play.saved();
        assert_eq!(mod_in(&plain), None);
        play.lay();

        play.load(&with_a_mod(&plain), is_filed);

        for _ in 0..2 {
            let saved = play.saved();
            assert_eq!(mod_in(&saved), bytes, "filed: {is_filed}");
            let ticket = play.file_save();
            assert_eq!(mod_in(&play.written(ticket)), bytes);
            play.load(&saved, is_filed);
        }
        play.assert_told(1, 10.0);
        play.go_back();
        assert_eq!(mod_in(&play.saved()), None, "it was not there then");

        play.load(&with_a_mod(&plain), is_filed);
        play.load(&plain, is_filed);
        assert_eq!(mod_in(&play.saved()), None, "of another game");

        play.load(&with_a_mod(&plain), is_filed);
        play.loads().zones().sections().reset();
        play.assert_told(0, 0.0);
        assert_eq!(mod_in(&play.saved()), None, "a new game");
    }
}

/// **A game no engine runs keeps every section as it is**, for the run that reads them.
#[test]
fn a_game_no_engine_runs_keeps_every_section() {
    let mut play = Play::new();
    play.tell(3, 30.0);
    let save = with_a_mod(&play.saved());
    let level = play.level.clone();
    let own = Some((level_id(), &*level.0));
    let (alone, mut world) = (
        SceneLoadHub::new(Arc::new(StampRevisions::new())),
        World::new(),
    );

    let read = alone.load_game(
        &mut world,
        GameToOpen {
            save: &save,
            level: own,
            levels: &level,
            without: &[],
        },
        &NoStamps,
    );
    read.expect("the game loads");
    let saved = alone.save_game(&mut world, own, GOAL, &NoLevels, &NoStamps);

    let (saved, _) = saved.expect("the game saves");
    let sections = parts(&saved).sections;
    assert_eq!(sections, parts(&save).sections);
    assert!(sections.contains_key(Quests::NAME));
    let mut again = Play::new();
    again.load(&saved, true);
    again.assert_told(3, 30.0);
}

/// **A section the save lacks takes its default**, whatever it held before the load.
#[test]
fn a_section_the_file_lacks_takes_its_default() {
    let mut play = Play::new();
    play.tell(3, 30.0);
    let save = with_sections(&play.saved(), |sections| {
        assert!(sections.remove(Clock::NAME).is_some(), "it was saved");
    });
    for is_filed in [true, false] {
        play.tell(5, 50.0);

        play.load(&save, is_filed);

        play.assert_told(3, 0.0);
    }
}

/// **A save with a section that does not read loads nothing**: it is named, and the world, the
/// zones and every section are as they were.
#[test]
fn a_section_that_cannot_be_read_changes_nothing() {
    let mut play = Play::new();
    play.walk(1.0);
    play.tell(1, 10.0);
    let sound = play.saved();
    let ticket = play.open_a_zone();
    play.settle();
    let opened = play.loads().take_outcome(ticket).expect("it landed");
    opened.expect("the level reads");
    play.walk(2.0);
    play.tell(2, 20.0);
    let before = play.standing();
    for bytes in [vec![], vec![0xC3], vec![0xC1; 40]] {
        let save = with_sections(&with_a_mod(&sound), |sections| {
            sections.insert(Quests::NAME.to_owned(), bytes);
        });
        for is_filed in [true, false] {
            match play.try_load(&save, is_filed) {
                Err(SerializationServiceError::SectionUnread(unread)) => {
                    assert_eq!(unread.name, Quests::NAME);
                }
                other => panic!("filed: {is_filed}: {other:?}"),
            }

            assert_eq!(play.standing(), before);
            play.assert_told(2, 20.0);
            assert_eq!(mod_in(&play.saved()), None);
        }
    }
    play.load(&sound, true);
    play.assert_told(1, 10.0);
}

/// **A load withdrawn leaves the sections as they are.**
#[test]
fn a_load_withdrawn_leaves_the_sections() {
    let mut play = Play::new();
    play.tell(1, 10.0);
    let save = play.saved();
    play.tell(2, 20.0);
    let (loads, game) = (play.loads(), play.game(&save));
    let ticket = loads.file(&mut play.world, game, Arc::new(NoStamps));

    loads.cancel(ticket);
    play.settle();

    play.assert_told(2, 20.0);
}

/// **A section that cannot be written fails the save, named**: the file stands, with nothing
/// made beside it; written once it can be.
#[test]
fn a_section_that_cannot_be_written_fails_the_save() {
    let mut play = Play::new();
    play.tell(1, 10.0);
    let ticket = play.file_save();
    let former = play.written(ticket).to_bytes();
    let own = play.level.clone();
    for mood in [1, 2] {
        play.set(Stubborn { mood });
        let ticket = play.file_save();
        play.saves().finish();
        let filed = play.saves().take_outcome(ticket).expect("it ended");
        let own = Some((level_id(), &*own.0));
        let at_the_call = play
            .loads()
            .save_game(&mut play.world, own, GOAL, &NoLevels, &NoStamps);

        for refused in [filed.map(drop), at_the_call.map(drop)] {
            match refused {
                Err(SerializationServiceError::SaveFailed(SaveError::Section { name, .. })) => {
                    assert_eq!(name, Stubborn::NAME, "mood {mood}");
                }
                other => panic!("mood {mood}: {other:?}"),
            }
        }
        assert!(std::fs::read(play.path()).expect("it stands") == former);
        let beside = std::fs::read_dir(play.folder.path()).expect("the folder");
        assert_eq!(beside.count(), 1, "mood {mood}: the file alone");
    }

    play.set(Stubborn { mood: 0 });
    play.tell(2, 20.0);
    let ticket = play.file_save();
    let saved = play.written(ticket);
    assert!(std::fs::read(former_of(&play.path())).expect("kept") == former);
    play.load(&saved, true);
    play.assert_told(2, 20.0);
}

/// **The section an app puts in the runtime is the one saved**, before the install or since,
/// once adopted, and the one a load fills.
#[test]
fn a_section_the_app_provides_is_the_one_saved() {
    let before = Arc::new(RwLock::new(Quests::at(1)));
    let mut runtime = Runtime::new();
    runtime.resources.insert(Arc::clone(&before));
    let mut play = Play::over(runtime);
    assert!(Arc::ptr_eq(&play.slot::<Quests>(), &before));
    let since = Arc::new(RwLock::new(Clock { seconds: 10.0 }));
    play.runtime.resources.insert(Arc::clone(&since));

    let loads = play.loads();
    loads.zones().sections().adopt(&mut play.runtime);

    assert!(Arc::ptr_eq(&play.slot::<Quests>(), &before));
    assert!(Arc::ptr_eq(&play.slot::<Clock>(), &since));
    let save = play.saved();
    let mut again = Play::new();
    again.load(&save, false);
    again.assert_told(1, 10.0);
    play.tell(2, 20.0);
    play.load(&save, true);
    assert_eq!(*before.read().expect("sound"), Quests::at(1));
    assert_eq!(since.read().expect("sound").seconds, 10.0);
}

/// **Another level, a zone opened or left, leave the sections as they are.**
#[test]
fn a_level_opened_leaves_the_sections() {
    let mut play = Play::new();
    play.tell(1, 10.0);
    let save = with_a_mod(&play.saved());
    play.load(&save, false);
    play.tell(2, 20.0);
    let source = play.level.source();

    let opened = play.file(LoadKind::Replace(source));
    opened.expect("the level opens");
    play.assert_told(2, 20.0);
    let ticket = play.open_a_zone();
    play.settle();
    let opened = play.loads().take_outcome(ticket).expect("it landed");
    opened.expect("the zone opens");
    let zone = khora_core::ecs::ZoneId::named("wood");
    let closed = (play.loads()).close_zone(&mut play.world, zone, Arc::new(NoStamps));
    assert!(closed);
    play.settle();
    play.assert_told(2, 20.0);
    play.loads().zones().forget_all(&mut play.world);

    play.assert_told(2, 20.0);
    assert_eq!(mod_in(&play.saved()), Some(of_a_mod().1));
}

/// **A game that was being loaded as a checkpoint was laid lands again after a return**, its
/// sections with it.
#[test]
fn a_load_that_lands_again_after_a_return_puts_its_sections() {
    let mut play = Play::new();
    play.tell(3, 30.0);
    let save = with_a_mod(&play.saved());
    play.tell(1, 10.0);
    let (loads, game) = (play.loads(), play.game(&save));
    loads.file(&mut play.world, game, Arc::new(NoStamps));
    play.lay();
    play.settle();
    play.assert_told(3, 30.0);
    play.tell(5, 50.0);
    play.loads().zones().sections().reset();

    play.go_back();

    play.assert_told(3, 30.0);
    assert_eq!(mod_in(&play.saved()), Some(of_a_mod().1));
    assert!(play.checkpoints().keep(&mut play.world));
    play.assert_told(3, 30.0);
}

/// **A save filed while a game is being loaded has the sections of when it was filed**, and of
/// two games that land in one frame the last filed gives its own.
#[test]
fn sections_saved_as_games_land_are_those_of_when_it_was_filed() {
    let mut play = Play::new();
    let saves = [3, 4].map(|stage| {
        play.tell(stage, 10.0 * f64::from(stage));
        play.saved()
    });
    play.walk(1.0);
    play.tell(1, 10.0);
    let loads = play.loads();
    for save in &saves {
        let game = play.game(save);
        loads.file(&mut play.world, game, Arc::new(NoStamps));
    }
    play.open_a_zone();
    let ticket = play.file_save();

    play.settle();

    play.assert_told(4, 40.0);
    let filed = play.written(ticket);
    play.load(&filed, true);
    play.assert_told(1, 10.0);
    assert_eq!(play.x(), 1.0);
}
