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

//! Game saves filed with a ticket that cannot be written: the former file
//! stands, the outcome says why, and the other saves are written.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::scene::SerializationGoal;
use khora_data::ecs::{Component, SemanticDomain};
use khora_data::scene::saving::{GameLevel, GameSave, SaveTicket};
use khora_data::scene::{NoLevels, SceneRecord, StampSource};
use khora_io::serialization::{SerializationService, SerializationServiceError};

use super::game_saves_off_the_frame::{written, Game, Host};
use super::imprints_made_in_play::Played;

/// How many saves of different files may wait to be written.
const BACKLOG: usize = 8;

/// How many outcomes nobody took are kept.
const KEPT_OUTCOMES: usize = 64;

/// Makes the file at `path` read-only, or writable again.
fn set_read_only(path: &Path, read_only: bool) {
    let mut permissions = std::fs::metadata(path).expect("the file").permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(read_only);
    std::fs::set_permissions(path, permissions).expect("the file's permissions");
}

/// Returns the names of the files in the folder of `path`, sorted.
fn beside(path: &Path) -> Vec<String> {
    let folder = path.parent().expect("a folder");
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Returns `save`, its level's file cut in half.
pub(super) fn with_a_damaged_level(mut save: GameSave) -> GameSave {
    let level = save
        .level
        .as_mut()
        .expect("the game has a level of its own");
    let base = Arc::make_mut(&mut level.file);
    let half = base.payload.len() / 2;
    base.payload.truncate(half);
    base.header.payload_length = half as u64;
    save
}

/// Stamps whose every read panics, as a decoder's bug does.
struct Panicking;

impl StampSource for Panicking {
    fn stamp(&self, _id: AssetUUID) -> Result<SceneRecord, String> {
        panic!("the stamp's decoder has a bug")
    }
}

thread_local! {
    /// Whether this test's next [`Brittle`] dropped panics.
    static BREAKS: Cell<bool> = const { Cell::new(false) };
}

/// A component no save keeps, whose drop panics once when told to.
#[derive(Clone)]
struct Brittle;

impl Component for Brittle {}

impl Drop for Brittle {
    fn drop(&mut self) {
        assert!(!BREAKS.with(|breaks| breaks.replace(false)), "it broke");
    }
}

/// Runs `then` with the next [`Brittle`] dropped panicking, whether it unwinds or not.
fn breaking_one(then: impl FnOnce()) {
    BREAKS.with(|breaks| breaks.set(true));
    let _ = catch_unwind(AssertUnwindSafe(then));
    BREAKS.with(|breaks| breaks.set(false));
}

/// Files `save` of `game` as it is, a component on its hero that the photo alone then holds.
fn file_holding_the_last_brittle(host: &Host, game: &mut Game, save: GameSave) -> SaveTicket {
    game.world
        .register_component::<Brittle>(SemanticDomain::Spatial);
    let holder = game.world.spawn(Brittle);
    let ticket = host.file(&mut game.world, save);
    assert!(game.world.despawn(holder));
    ticket
}

/// A file that cannot be replaced, or whose folder cannot be made, stands byte for
/// byte; the outcome names it and says why.
#[test]
fn a_save_cut_short_leaves_the_former_file() {
    let host = Host::new();
    let mut game = Game::new();
    let read_only = host.path("slot.sav");
    let save = game.save_to(read_only.clone());
    let first = host.file(game.at(1.0), save);
    host.run();
    written(host.hub.take_outcome(first));
    let former = std::fs::read(&read_only).expect("the former save");
    set_read_only(&read_only, true);
    // Its folder's place is taken by a file: the folder cannot be made.
    let under_a_file = read_only.join("slot.sav");

    let to_read_only = game.save_to(read_only.clone());
    let to_no_folder = game.save_to(under_a_file.clone());
    let refused = host.file(game.at(2.0), to_read_only);
    let nowhere = host.file(game.at(2.0), to_no_folder);
    host.run();
    set_read_only(&read_only, false);

    for (ticket, asked) in [(refused, &read_only), (nowhere, &under_a_file)] {
        let outcome = host.hub.take_outcome(ticket);
        let Some(Err(refusal)) = outcome else {
            panic!("{}: {outcome:?}", asked.display());
        };
        let SerializationServiceError::NotWritten { path, error } = &refusal else {
            panic!("refused for another reason: {refusal:?}");
        };
        assert_eq!(path, asked);
        let message = refusal.to_string();
        assert!(message.contains(&error.to_string()), "{message}");
        assert!(message.contains(&asked.display().to_string()), "{message}");
    }
    let bytes = std::fs::read(&read_only).expect("the former save");
    assert!(bytes == former, "the former save was touched");
    assert_eq!(beside(&read_only), ["slot.sav"], "something is left beside");

    let again = game.save_to(read_only.clone());
    let ticket = host.file(game.at(3.0), again);
    host.run();
    written(host.hub.take_outcome(ticket));
    assert_eq!(game.hero_in(&read_only), 3.0);
}

/// A save whose level cannot be read fails for the reason the synchronous save gives, and writes nothing.
#[test]
fn a_save_whose_level_cannot_be_read_writes_nothing() {
    let host = Host::new();
    let mut game = Game::new();
    let (slot, empty) = (host.path("slot.sav"), host.path("empty.sav"));
    let save = game.save_to(slot.clone());
    host.file(game.at(1.0), save);
    host.run();

    for path in [&slot, &empty] {
        let save = with_a_damaged_level(game.save_to(path.clone()));
        let level = save
            .level
            .as_ref()
            .expect("the game has a level of its own");
        let expected = SerializationService::new()
            .save_game(&game.world, level.id, &level.file, save.goal)
            .expect_err("half a level does not read");
        let ticket = host.file(game.at(2.0), save);
        host.run();

        let outcome = host.hub.take_outcome(ticket);
        let Some(Err(refusal)) = outcome else {
            panic!("{}: {outcome:?}", path.display());
        };
        assert!(
            matches!(refusal, SerializationServiceError::ReadFailed(_)),
            "{refusal:?}"
        );
        assert_eq!(refusal.to_string(), expected.to_string());
    }

    assert_eq!(game.hero_in(&slot), 1.0, "the former save was touched");
    assert!(!empty.exists(), "something was written");
}

/// A save that panics fails, its former file standing; the ones filed after it are written.
#[test]
fn a_save_that_panics_fails_alone() {
    let host = Host::new();
    let mut game = Game::new();
    let mut laid = Played::new();
    let (slot, other) = (host.path("slot.sav"), host.path("other.sav"));
    let save = game.save_to(slot.clone());
    host.file(game.at(1.0), save);
    host.run();

    let save = GameSave {
        path: slot.clone(),
        level: Some(GameLevel {
            id: laid.level,
            file: Arc::new(laid.level_file.clone()),
        }),
        goal: SerializationGoal::EditorInterchange,
    };
    let panicking = host.hub.file(
        &mut laid.world,
        save,
        Arc::new(NoLevels),
        Arc::new(Panicking),
    );
    let save = game.save_to(other.clone());
    let next = host.file(game.at(2.0), save);
    host.run();

    let outcome = host.hub.take_outcome(panicking);
    let Some(Err(refusal)) = outcome else {
        panic!("a save that panicked ended well: {outcome:?}");
    };
    let message = refusal.to_string();
    assert!(
        message.contains("the stamp's decoder has a bug"),
        "{message}"
    );
    assert!(!host.hub.is_pending(panicking));
    assert_eq!(game.hero_in(&slot), 1.0, "the former save was touched");
    written(host.hub.take_outcome(next));
    assert_eq!(game.hero_in(&other), 2.0);

    let save = game.save_to(slot.clone());
    let again = host.file(game.at(3.0), save);
    host.run();
    written(host.hub.take_outcome(again));
    assert_eq!(game.hero_in(&slot), 3.0);
}

/// The photo of a save written is let go off the frame: a component whose drop panics there
/// takes no other save of the run with it.
#[test]
fn a_save_whose_photo_panics_when_let_go_fails_alone() {
    let host = Host::new();
    let mut game = Game::new();
    let (slot, other) = (host.path("slot.sav"), host.path("other.sav"));
    let save = game.save_to(slot);
    file_holding_the_last_brittle(&host, &mut game, save);
    let save = game.save_to(other.clone());
    let next = host.file(game.at(2.0), save);

    breaking_one(|| host.run());
    host.run();

    assert!(!host.hub.is_pending(next), "it is never answered");
    written(host.hub.take_outcome(next));
    assert_eq!(game.hero_in(&other), 2.0);
}

/// The photo of a save replaced is let go as the newer one is filed: a component whose drop
/// panics there leaves the hub taking saves.
#[test]
fn a_replaced_save_whose_photo_panics_when_let_go_stops_no_other() {
    let host = Host::new();
    let mut game = Game::new();
    let (slot, other) = (host.path("slot.sav"), host.path("other.sav"));
    let save = game.save_to(slot);
    let replaced = file_holding_the_last_brittle(&host, &mut game, save.clone());
    breaking_one(|| {
        host.file(&mut game.world, save);
    });
    assert!(!host.hub.is_pending(replaced));

    let save = game.save_to(other.clone());
    let next = host.file(game.at(2.0), save);
    host.run();

    assert!(!host.hub.is_pending(next), "it is never answered");
    written(host.hub.take_outcome(next));
    assert_eq!(game.hero_in(&other), 2.0);
}

/// A paced run gives back a save replaced meanwhile, and lets go of its photo: a component whose
/// drop panics there leaves the hub taking saves.
#[test]
fn a_replaced_save_given_back_whose_photo_panics_stops_no_other() {
    let host = Host::new();
    let mut game = Game::new();
    let (slot, other) = (host.path("slot.sav"), host.path("other.sav"));
    let save = game.save_to(slot.clone());
    let replaced = file_holding_the_last_brittle(&host, &mut game, save.clone());
    let taken = host.requests.drain();
    let newer = host.file(game.at(2.0), save);
    assert!(!host.hub.is_pending(replaced));

    breaking_one(|| host.requests.restore(taken));
    let save = game.save_to(other.clone());
    let next = host.file(game.at(3.0), save);
    host.run();

    for (ticket, path, x) in [(newer, &slot, 2.0), (next, &other, 3.0)] {
        assert!(!host.hub.is_pending(ticket), "{ticket:?} is never answered");
        written(host.hub.take_outcome(ticket));
        assert_eq!(game.hero_in(path), x);
    }
}

/// Where a folder stands, or a path names no file, nothing is written and the outcome says so.
#[test]
fn a_save_to_a_path_no_file_can_take_is_refused() {
    let host = Host::new();
    let mut game = Game::new();
    let folder = host.path("slot.sav");
    std::fs::create_dir(&folder).expect("a folder");
    let root = folder.ancestors().last().expect("a root").to_path_buf();

    for path in [folder.clone(), root, PathBuf::new()] {
        let save = game.save_to(path.clone());
        let ticket = host.file(game.at(1.0), save);
        host.run();
        let outcome = host.hub.take_outcome(ticket);
        let Some(Err(SerializationServiceError::NotWritten { path: named, .. })) = &outcome else {
            panic!("{}: {outcome:?}", path.display());
        };
        assert_eq!(*named, path);
    }

    assert!(folder.is_dir());
    assert_eq!(beside(&folder), ["slot.sav"], "something is left beside");
}

/// Past eight files waiting, a save of one more fails at once; one of a file that waits
/// still takes its place.
#[test]
fn a_save_past_the_backlog_fails_at_once() {
    let host = Host::new();
    let mut game = Game::new();
    let paths: Vec<_> = (0..=BACKLOG)
        .map(|slot| host.path(&format!("slot-{slot}.sav")))
        .collect();
    let file = |game: &mut Game, slot: usize, x: f32| {
        let save = game.save_to(paths[slot].clone());
        host.file(game.at(x), save)
    };
    let mut waiting: Vec<_> = (0..BACKLOG)
        .map(|slot| file(&mut game, slot, 1.0))
        .collect();

    let refused = file(&mut game, BACKLOG, 1.0);

    assert!(!host.hub.is_pending(refused));
    let outcome = host.hub.take_outcome(refused);
    assert!(matches!(outcome, Some(Err(_))), "{outcome:?}");

    waiting[0] = file(&mut game, 0, 2.0);
    assert!(host.hub.is_pending(waiting[0]), "its file waited already");
    host.run();
    for ticket in waiting {
        written(host.hub.take_outcome(ticket));
    }
    assert_eq!(game.hero_in(&paths[0]), 2.0);
    assert!(!paths[BACKLOG].exists(), "the save refused was written");
    let retried = file(&mut game, BACKLOG, 3.0);
    host.run();
    written(host.hub.take_outcome(retried));
}

/// Outcomes nobody takes do not pile up: the last sixty-four are kept, the oldest go first.
#[test]
fn only_the_last_outcomes_nobody_took_are_kept() {
    let host = Host::new();
    let mut game = Game::new();
    // Refused before anything is written, so the test costs no disk.
    let save = with_a_damaged_level(game.save_to(host.path("slot.sav")));

    let tickets: Vec<_> = (0..KEPT_OUTCOMES + 3)
        .map(|_| {
            let ticket = host.file(&mut game.world, save.clone());
            host.run();
            ticket
        })
        .collect();

    let (forgotten, kept) = tickets.split_at(3);
    for ticket in forgotten {
        assert!(host.hub.take_outcome(*ticket).is_none(), "{ticket:?}");
    }
    for ticket in kept {
        let outcome = host.hub.take_outcome(*ticket);
        assert!(matches!(outcome, Some(Err(_))), "{ticket:?}: {outcome:?}");
    }
}
