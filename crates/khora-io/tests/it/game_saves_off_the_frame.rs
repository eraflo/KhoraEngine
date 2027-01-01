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

//! Game saves filed with a ticket and written off the frame: what the file
//! holds, and which of several saves stands. The `loading` family's run is
//! played by hand: the requests waiting are taken, and each handed to the
//! runtime's `GameSaving`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::event::Channel;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::Runtime;
use khora_data::ecs::{AssetRef, Name, Transform, World};
use khora_data::scene::record::ReportEntry;
use khora_data::scene::saving::{GameLevel, GameSave, GameSaveRequest, GameSaving, SaveTicket};
use khora_data::scene::{NoLevels, NoStamps, StampRevisions, StampSource};
use khora_io::game_saves::{install_game_saving, GameSaveHub, GameSaveOutcome, SaveEnd};
use khora_io::scene_loads::install_scene_loading;
use khora_io::serialization::SerializationService;

use super::game_saves::{played, GOALS};
use super::imprints_made_in_play::Played;
use super::stamp_scenes::{observed, renamed_sight, Library};

/// A runtime wired as the engine wires the game saves, and a folder to write them in.
pub(super) struct Host {
    pub(super) hub: Arc<GameSaveHub>,
    pub(super) requests: Channel<GameSaveRequest>,
    pub(super) saving: Arc<dyn GameSaving>,
    revisions: Arc<StampRevisions>,
    folder: tempfile::TempDir,
}

impl Host {
    pub(super) fn new() -> Self {
        let mut runtime = Runtime::new();
        install_scene_loading(&mut runtime);
        install_game_saving(&mut runtime);
        let held = &runtime.resources;
        Self {
            hub: held.get::<Arc<GameSaveHub>>().cloned().expect("a hub"),
            requests: held
                .get::<Channel<GameSaveRequest>>()
                .cloned()
                .expect("the saves' channel"),
            saving: held
                .get::<Arc<dyn GameSaving>>()
                .cloned()
                .expect("who writes them"),
            revisions: held
                .get::<Arc<StampRevisions>>()
                .cloned()
                .expect("the stamps' revisions"),
            folder: tempfile::tempdir().expect("a temporary folder"),
        }
    }

    /// Returns where the save called `name` is written.
    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Files `save` of `world`, whose stamps are read nowhere.
    pub(super) fn file(&self, world: &mut World, save: GameSave) -> SaveTicket {
        self.hub
            .file(world, save, Arc::new(NoLevels), Arc::new(NoStamps))
    }

    /// Writes the saves waiting, as one run of the `loading` family does.
    pub(super) fn run(&self) {
        for request in self.requests.drain() {
            self.saving.save(request);
        }
    }
}

/// A game on a level of one hero, whose place tells one moment from another.
pub(super) struct Game {
    pub(super) world: World,
    pub(super) hero: EntityId,
    level: AssetUUID,
    base: Arc<SceneFile>,
}

impl Game {
    pub(super) fn new() -> Self {
        let mut world = World::new();
        let hero = world.spawn((Transform::identity(), Name::new("Hero")));
        world.mark_authored(hero).expect("authored");
        let base = SerializationService::new()
            .save_world(&world, SerializationGoal::EditorInterchange)
            .expect("the level saves");
        Self {
            world,
            hero,
            level: AssetUUID::new_v5("scenes/hero.kscene"),
            base: Arc::new(base),
        }
    }

    /// Moves the hero to `x`.
    pub(super) fn at(&mut self, x: f32) -> &mut World {
        self.world
            .get_mut::<Transform>(self.hero)
            .expect("placed")
            .translation
            .x = x;
        &mut self.world
    }

    /// Returns the save of this game to `path`.
    pub(super) fn save_to(&self, path: PathBuf) -> GameSave {
        GameSave {
            path,
            level: Some(GameLevel {
                id: self.level,
                file: Arc::clone(&self.base),
            }),
            goal: SerializationGoal::EditorInterchange,
        }
    }

    /// Returns the bytes `save` of this game holds, written at once.
    fn saved_at_once(&self, save: &GameSave) -> (Vec<u8>, Vec<ReportEntry>) {
        let level = save
            .level
            .as_ref()
            .expect("the game has a level of its own");
        let (file, left_out) = SerializationService::new()
            .save_game_reporting(&self.world, level.id, &level.file, save.goal)
            .expect("the game saves");
        (file.to_bytes(), left_out)
    }

    /// Returns where the hero stands in the game the file at `path` holds.
    pub(super) fn hero_in(&self, path: &Path) -> f32 {
        let mut loaded = World::new();
        SerializationService::new()
            .load_game(&mut loaded, &on_disk(path), self.level, &self.base)
            .expect("the save loads");
        let hero = self.world.persistent_id(self.hero).expect("a live entity");
        let hero = loaded.entity_with_id(hero).expect("the hero is saved");
        loaded.get::<Transform>(hero).expect("placed").translation.x
    }
}

/// Returns the scene file at `path`.
fn on_disk(path: &Path) -> SceneFile {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    SceneFile::from_bytes(&bytes).expect("the save parses")
}

/// Returns what a save left out, which must have been written.
pub(super) fn written(outcome: Option<GameSaveOutcome>) -> Vec<ReportEntry> {
    match outcome {
        Some(Ok(SaveEnd::Written(left_out))) => left_out,
        other => panic!("the save was not written: {other:?}"),
    }
}

/// Returns whether a newer save of the same file took this one's place.
pub(super) fn is_replaced(outcome: &Option<GameSaveOutcome>) -> bool {
    matches!(outcome, Some(Ok(SaveEnd::Replaced)))
}

/// The game saves are filed, taken and written through three resources, which a
/// second installation leaves as they are.
#[test]
fn installing_the_game_saves_twice_keeps_the_hub_and_the_saves_waiting() {
    let mut runtime = Runtime::new();
    install_scene_loading(&mut runtime);
    install_game_saving(&mut runtime);
    let hub = runtime.resources.get::<Arc<GameSaveHub>>().cloned();
    let hub = hub.expect("the hub hosts file with");
    let folder = tempfile::tempdir().expect("a temporary folder");
    let mut game = Game::new();
    let save = game.save_to(folder.path().join("slot.sav"));
    let ticket = hub.file(game.at(1.0), save, Arc::new(NoLevels), Arc::new(NoStamps));

    install_game_saving(&mut runtime);

    let kept = runtime.resources.get::<Arc<GameSaveHub>>().expect("a hub");
    assert!(Arc::ptr_eq(kept, &hub), "the hub was replaced");
    let requests = runtime.resources.get::<Channel<GameSaveRequest>>();
    let waiting = requests.expect("the saves' channel").drain();
    let [request] = <[GameSaveRequest; 1]>::try_from(waiting).expect("one save waits");
    assert_eq!(request.ticket, ticket);
    let saving = runtime.resources.get::<Arc<dyn GameSaving>>();
    saving.expect("who writes them").save(request);
    assert!(written(hub.take_outcome(ticket)).is_empty());
}

/// For every goal, a save filed is the file `save_game` gives, byte for byte: scripts,
/// spawns, destructions and an imprint made in play. It loads as the world saved.
#[test]
fn a_filed_save_equals_a_synchronous_one() {
    let host = Host::new();
    let (scripts, laid) = (played(), Played::new());
    for (what, mut world, level, base, library) in [
        (
            "scripts",
            scripts.world,
            scripts.level,
            scripts.level_file,
            Library::default(),
        ),
        (
            "an imprint",
            laid.world,
            laid.level,
            laid.level_file,
            laid.library,
        ),
    ] {
        let base = Arc::new(base);
        for goal in GOALS {
            let at_once = library
                .service()
                .save_game(&world, level, &base, goal)
                .unwrap_or_else(|e| panic!("{what}, {goal:?}: the game does not save: {e}"));
            let path = host.path("slot.sav");
            let save = GameSave {
                path: path.clone(),
                level: Some(GameLevel {
                    id: level,
                    file: Arc::clone(&base),
                }),
                goal,
            };

            let ticket = host.hub.file(
                &mut world,
                save,
                Arc::new(NoLevels),
                Arc::new(library.clone()),
            );
            host.run();

            let left_out = written(host.hub.take_outcome(ticket));
            assert!(left_out.is_empty(), "{what}, {goal:?}: {left_out:?}");
            let bytes = std::fs::read(&path).expect("the save is written");
            assert!(bytes == at_once.to_bytes(), "{what}, {goal:?}: other bytes");
            let mut loaded = World::new();
            library
                .service()
                .load_game(&mut loaded, &on_disk(&path), level, &base)
                .unwrap_or_else(|e| panic!("{what}, {goal:?}: the save does not load: {e}"));
            assert_eq!(observed(&loaded), observed(&world), "{what}, {goal:?}");
        }
    }
}

/// The world goes on between the filing and the write: the file holds the moment it was filed.
#[test]
fn a_filed_save_holds_the_world_as_it_was_when_filed() {
    let host = Host::new();
    let mut game = Game::new();
    let loot = game
        .at(3.0)
        .spawn((Transform::identity(), Name::new("Loot")));
    let save = game.save_to(host.path("slot.sav"));
    let (expected, _) = game.saved_at_once(&save);

    let ticket = host.file(&mut game.world, save);
    game.at(8.0).despawn(loot);
    game.world
        .spawn((Transform::identity(), Name::new("Late comer")));
    host.run();

    written(host.hub.take_outcome(ticket));
    let bytes = std::fs::read(host.path("slot.sav")).expect("the save is written");
    assert!(
        bytes == expected,
        "what came after the filing is in the file"
    );
}

/// What a save leaves out, a mesh made in code, is in its outcome as the synchronous save reports it.
#[test]
fn what_a_filed_save_left_out_is_in_its_outcome() {
    let host = Host::new();
    let mut game = Game::new();
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    game.world.add_component(game.hero, made).expect("attached");
    let save = game.save_to(host.path("slot.sav"));
    let (_, expected) = game.saved_at_once(&save);
    assert!(!expected.is_empty(), "the mesh made in code is saved");

    let ticket = host.file(&mut game.world, save);
    host.run();

    assert_eq!(written(host.hub.take_outcome(ticket)), expected);
}

/// The world's imprints follow their edited stamp before the save is written: it is
/// compared with the stamp they were laid from when it was filed.
#[test]
fn a_stamp_that_moves_on_after_filing_does_not_change_the_save() {
    let host = Host::new();
    let mut game = Played::new();
    let edited = renamed_sight(&game.turret);
    let library = Library::default().with(game.stamp, edited.clone());
    let base = Arc::new(game.level_file.clone());
    let goal = SerializationGoal::EditorInterchange;
    let expected = game.saved(goal).to_bytes();
    let against_the_edit = library
        .service()
        .save_game(&game.world, game.level, &base, goal)
        .expect("the game saves");
    assert!(
        against_the_edit.to_bytes() != expected,
        "the edit must show in a save"
    );
    host.revisions
        .as_laid(game.stamp, || game.library.stamp(game.stamp))
        .expect("the world's imprint was laid from it");
    let path = host.path("slot.sav");
    let save = GameSave {
        path: path.clone(),
        level: Some(GameLevel {
            id: game.level,
            file: base,
        }),
        goal,
    };

    let ticket = host
        .hub
        .file(&mut game.world, save, Arc::new(NoLevels), Arc::new(library));
    let then = StampRevisions::new();
    then.as_laid(game.stamp, || Ok(edited)).expect("read");
    host.revisions.put_back(&then.held_now());
    host.run();

    assert!(written(host.hub.take_outcome(ticket)).is_empty());
    let bytes = std::fs::read(path).expect("the save is written");
    assert!(bytes == expected, "the save follows the edited stamp");
}

/// A save is pending until it is written; its outcome is then taken once.
#[test]
fn a_save_is_pending_until_its_outcome_is_filed_and_the_outcome_is_taken_once() {
    let host = Host::new();
    let mut game = Game::new();
    let save = game.save_to(host.path("slot.sav"));

    let ticket = host.file(game.at(1.0), save);
    assert!(host.hub.is_pending(ticket));
    assert!(host.hub.take_outcome(ticket).is_none(), "still in flight");
    host.run();

    assert!(!host.hub.is_pending(ticket));
    written(host.hub.take_outcome(ticket));
    assert!(host.hub.take_outcome(ticket).is_none(), "taken twice");
    let unknown = SaveTicket(ticket.0 + 1);
    assert!(!host.hub.is_pending(unknown), "no save was filed as it");
    assert!(host.hub.take_outcome(unknown).is_none());
}

/// Two saves of one file, each written before the next is filed, are both written.
#[test]
fn saves_of_one_file_land_in_order() {
    let host = Host::new();
    let mut game = Game::new();
    let path = host.path("slot.sav");
    let mut tickets = Vec::new();

    for x in [1.0, 2.0] {
        let save = game.save_to(path.clone());
        tickets.push(host.file(game.at(x), save));
        host.run();
        assert_eq!(game.hero_in(&path), x);
    }

    assert_ne!(tickets[0], tickets[1]);
    for ticket in tickets {
        written(host.hub.take_outcome(ticket));
    }
}

/// A save filed while an older one of its file waits takes its place; the older one's ticket says so.
#[test]
fn a_newer_save_replaces_one_not_started() {
    let host = Host::new();
    let mut game = Game::new();
    let path = host.path("slot.sav");

    let save = game.save_to(path.clone());
    let older = host.file(game.at(1.0), save.clone());
    let newer = host.file(game.at(2.0), save);
    assert_eq!(host.requests.len(), 1, "the older one still waits");
    host.run();

    let outcome = host.hub.take_outcome(older);
    assert!(is_replaced(&outcome), "{outcome:?}");
    assert!(!host.hub.is_pending(older));
    written(host.hub.take_outcome(newer));
    assert_eq!(game.hero_in(&path), 2.0);
}

/// A save a run took is handed over once a newer one of its file is written: the newer one stands.
#[test]
fn a_save_handed_over_after_a_newer_one_was_written_does_not_overwrite_it() {
    let host = Host::new();
    let mut game = Game::new();
    let path = host.path("slot.sav");
    let save = game.save_to(path.clone());
    let older = host.file(game.at(1.0), save.clone());
    let taken = host.requests.drain();
    let newer = host.file(game.at(2.0), save);
    host.run();

    for request in taken {
        host.saving.save(request);
    }

    assert_eq!(game.hero_in(&path), 2.0, "the older save overwrote it");
    let outcome = host.hub.take_outcome(older);
    assert!(is_replaced(&outcome), "{outcome:?}");
    written(host.hub.take_outcome(newer));
}

/// A run gives back a save past its budget while a newer one of its file waits: the
/// older one goes, and its ticket is answered all the same.
#[test]
fn a_save_given_back_behind_a_newer_one_is_answered_as_replaced() {
    let host = Host::new();
    let mut game = Game::new();
    let path = host.path("slot.sav");
    let save = game.save_to(path.clone());
    let older = host.file(game.at(1.0), save.clone());
    let taken = host.requests.drain();
    let newer = host.file(game.at(2.0), save);
    host.requests.restore(taken);
    host.run();

    assert!(!host.hub.is_pending(older), "its ticket is never answered");
    let outcome = host.hub.take_outcome(older);
    assert!(is_replaced(&outcome), "{outcome:?}");
    written(host.hub.take_outcome(newer));
    assert_eq!(game.hero_in(&path), 2.0);
}

/// Saves of two files, one in a folder not made yet, are both written, each its own moment.
#[test]
fn saves_of_two_files_never_replace_each_other() {
    let host = Host::new();
    let mut game = Game::new();
    let (first, second) = (host.path("one.sav"), host.path("slots/two.sav"));

    let to_first = game.save_to(first.clone());
    let to_second = game.save_to(second.clone());
    let tickets = [
        host.file(game.at(1.0), to_first),
        host.file(game.at(2.0), to_second),
    ];
    host.run();

    for ticket in tickets {
        written(host.hub.take_outcome(ticket));
    }
    assert_eq!((game.hero_in(&first), game.hero_in(&second)), (1.0, 2.0));
}

/// `finish` writes every save waiting before it returns, once; the hub still takes saves after it.
#[test]
fn finish_writes_every_save_still_waiting() {
    let host = Host::new();
    let mut game = Game::new();
    let paths = [host.path("one.sav"), host.path("two.sav")];
    let tickets: Vec<_> = paths
        .iter()
        .zip([1.0, 2.0])
        .map(|(path, x)| {
            let save = game.save_to(path.clone());
            host.file(game.at(x), save)
        })
        .collect();

    host.hub.finish();

    assert!(host.requests.is_empty(), "a save still waits");
    for ticket in tickets {
        assert!(!host.hub.is_pending(ticket));
        written(host.hub.take_outcome(ticket));
    }
    assert_eq!(
        (game.hero_in(&paths[0]), game.hero_in(&paths[1])),
        (1.0, 2.0)
    );

    host.hub.finish();
    let save = game.save_to(paths[0].clone());
    let ticket = host.file(game.at(5.0), save);
    host.hub.finish();
    written(host.hub.take_outcome(ticket));
    assert_eq!(game.hero_in(&paths[0]), 5.0);
}

/// A run took two saves and is at the first when the hub is told to finish: the second is
/// written before `finish` returns, whatever becomes of what the run holds.
#[test]
fn finish_writes_a_save_a_run_took_and_has_not_started() {
    let host = Host::new();
    let mut game = Game::new();
    let path = host.path("slot.sav");
    let save = game.save_to(path.clone());
    let ticket = host.file(game.at(1.0), save);
    let taken = host.requests.drain();

    host.hub.finish();

    let is_pending = host.hub.is_pending(ticket);
    host.requests.restore(taken);
    assert!(!is_pending, "it still waits once all is finished");
    written(host.hub.take_outcome(ticket));
    assert_eq!(game.hero_in(&path), 1.0);
}

/// One file under two spellings: the save a run holds never lands over the newer one
/// `finish` wrote.
#[test]
fn a_save_a_run_holds_does_not_overwrite_a_newer_one_of_its_file_spelled_otherwise() {
    let host = Host::new();
    let mut game = Game::new();
    std::fs::create_dir(host.path("slots")).expect("a folder");
    let (path, spelled) = (host.path("slot.sav"), host.path("slots/../slot.sav"));
    let save = game.save_to(path.clone());
    host.file(game.at(1.0), save);
    let taken = host.requests.drain();
    let save = game.save_to(spelled);
    let newer = host.file(game.at(2.0), save);

    host.hub.finish();
    for request in taken {
        host.saving.save(request);
    }

    written(host.hub.take_outcome(newer));
    assert_eq!(game.hero_in(&path), 2.0, "the older save overwrote it");
}

/// Requests given back once a newer save of their file was written take no room from the
/// saves filed next: as many files as may wait are all written.
#[test]
fn a_save_given_back_too_late_takes_no_other_ones_place() {
    const BACKLOG: usize = 8;
    let host = Host::new();
    let mut game = Game::new();
    let save = game.save_to(host.path("slot.sav"));
    host.file(game.at(1.0), save.clone());
    let taken = host.requests.drain();
    host.file(game.at(2.0), save);
    host.hub.finish();
    host.requests.restore(taken);

    let tickets: Vec<_> = (0..BACKLOG)
        .map(|slot| {
            let save = game.save_to(host.path(&format!("slot-{slot}.sav")));
            host.file(game.at(3.0), save)
        })
        .collect();
    host.run();

    for ticket in tickets {
        assert!(!host.hub.is_pending(ticket), "{ticket:?} is never answered");
        written(host.hub.take_outcome(ticket));
    }
}
