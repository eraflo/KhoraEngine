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
//! A game saved and loaded with its zones, and all that can be seen of one.

use std::path::Path;
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_data::ecs::{Light, Name, Parent, Transform, Traveller, World};
use khora_data::scene::loading::{LoadKind, LoadTicket};
use khora_data::scene::saving::{GameLevel, GameSave, SaveTicket};
use khora_data::scene::SaveFile;
use khora_io::game_saves::{GameSaveHub, GameSaveOutcome, SaveEnd};
use khora_io::levels::{LevelSource, NoLevels};
use khora_io::scene_loads::LoadOutcome;
use khora_io::zones::ZoneState;

use super::references::aimed_at;
use super::rig::{placed, put, stand, Files, Journey};
use crate::stamped_project::{asset, bytes, Engine, StampedProject};

/// The level of the game itself, where it has one.
pub(super) const HOUSE: &str = "levels/house.kscene";

/// The goal of a save whose encoding is not what a test is about.
const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// Fills a level with three trees at 1, 2 and 3, and a lit lamp at 4.
pub(super) fn trees_and_a_lamp(world: &mut World) {
    for n in [1, 2, 3] {
        put(world, n, &format!("Tree {n}"), n as f32);
    }
    let lamp = put(world, 4, "Lamp", 4.0);
    world.add_component(lamp, Light::point()).expect("unlit");
}

/// Returns a game that starts in the house, every level of `paths` and the house holding
/// [`trees_and_a_lamp`].
pub(super) fn in_the_house(paths: &[&str]) -> Journey {
    let mut journey = Journey::new();
    for path in paths.iter().chain(&[HOUSE]) {
        journey.levels.author(path, trees_and_a_lamp);
    }
    start_in_the_house(&mut journey);
    journey
}

/// Starts the game of `journey` in the house, as its author left it.
pub(super) fn start_in_the_house(journey: &mut Journey) {
    let house = file_of(&journey.levels, HOUSE);
    let ticket = journey.engine.file(LoadKind::Replace(bytes(&house)));
    journey.settle();
    journey.engine.assert_landed(ticket);
}

/// Returns the scene file of the level at `path`, as it is today.
pub(super) fn file_of(levels: &Files, path: &str) -> SceneFile {
    SceneFile::from_bytes(&levels.read(path)).expect("a scene file")
}

/// Returns a hub saving the game of `journey` with its zones.
pub(super) fn saves_of(journey: &Journey) -> GameSaveHub {
    let hub = journey.engine.hub();
    let revisions = Arc::clone(hub.revisions());
    GameSaveHub::new(revisions).with_zones(Arc::clone(hub.zones()))
}

/// Files a save of `journey` to `path`, over the level at `own` for the game itself.
pub(super) fn file_save(
    journey: &mut Journey,
    saves: &GameSaveHub,
    path: &Path,
    own: Option<&str>,
    goal: SerializationGoal,
) -> SaveTicket {
    let level = own.map(|own| GameLevel {
        id: asset(own),
        file: Arc::new(file_of(&journey.levels, own)),
    });
    let save = GameSave {
        path: path.to_owned(),
        level,
        goal,
    };
    let stamps = journey.engine.library();
    saves.file(&mut journey.engine.world, save, Arc::new(NoLevels), stamps)
}

/// Returns the game's file at `path`.
#[track_caller]
pub(super) fn on_disk(path: &Path) -> SceneFile {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    SceneFile::from_bytes(&bytes).expect("the save parses")
}

/// Fails unless `outcome` is of a save written, nothing left out.
#[track_caller]
pub(super) fn assert_written(outcome: Option<GameSaveOutcome>) {
    match outcome {
        Some(Ok(SaveEnd::Written(left_out))) => assert_eq!(left_out, []),
        other => panic!("the game is not written: {other:?}"),
    }
}

/// Returns the save of `journey` as it is, written for `goal`.
#[track_caller]
pub(super) fn save_for(
    journey: &mut Journey,
    own: Option<&str>,
    goal: SerializationGoal,
) -> SceneFile {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let path = folder.path().join("slot.ksave");
    let saves = saves_of(journey);
    let ticket = file_save(journey, &saves, &path, own, goal);
    saves.finish();
    assert_written(saves.take_outcome(ticket));
    on_disk(&path)
}

/// Returns the save of `journey` as it is, over the level at `own` for the game itself.
#[track_caller]
pub(super) fn save(journey: &mut Journey, own: Option<&str>) -> SceneFile {
    save_for(journey, own, GOAL)
}

/// Returns the parts of the save `file`.
#[track_caller]
pub(super) fn parts(file: &SceneFile) -> SaveFile {
    SaveFile::read(file).unwrap_or_else(|error| panic!("the save reads: {error:?}"))
}

/// Files the load of `save`, over the levels of `journey` as they are today.
pub(super) fn file_load(journey: &mut Journey, save: &SceneFile, own: Option<&str>) -> LoadTicket {
    let levels: Arc<dyn LevelSource> = journey.levels.clone();
    file_load_reading(journey, save, own, levels)
}

/// Files the load of `save`, the levels of its zones read from `levels`.
pub(super) fn file_load_reading(
    journey: &mut Journey,
    save: &SceneFile,
    own: Option<&str>,
    levels: Arc<dyn LevelSource>,
) -> LoadTicket {
    let level = own.map(|own| (asset(own), bytes(&file_of(&journey.levels, own))));
    journey.engine.file(LoadKind::Game {
        save: bytes(save),
        level,
        levels,
        without: Vec::new(),
    })
}

/// Loads `save` in `journey`, and returns what came of it.
#[track_caller]
pub(super) fn try_load(journey: &mut Journey, save: &SceneFile, own: Option<&str>) -> LoadOutcome {
    let ticket = file_load(journey, save, own);
    journey.settle();
    let outcome = journey.engine.hub().take_outcome(ticket);
    outcome.expect("it landed or was refused")
}

/// Loads `save` in `journey`, which adapts nothing of it.
#[track_caller]
pub(super) fn load(journey: &mut Journey, save: &SceneFile, own: Option<&str>) {
    let report = try_load(journey, save, own);
    let report = report.unwrap_or_else(|error| panic!("the game loads: {error}"));
    assert!(report.is_clean(), "{report:?}");
}

/// Returns another run of the game of `journey`, which opened nothing yet: the same levels
/// and stamps, an empty world.
pub(super) fn another(journey: &Journey) -> Journey {
    Journey {
        engine: Engine::over(&journey.project),
        project: StampedProject::new(),
        levels: Arc::clone(&journey.levels),
        sheets_wait: false,
        sweeps_wait: false,
        sweeps_run: 0,
    }
}

/// Returns another run of the game of `journey`, `save` loaded in it.
#[track_caller]
pub(super) fn loaded(journey: &Journey, save: &SceneFile, own: Option<&str>) -> Journey {
    let mut other = another(journey);
    load(&mut other, save, own);
    other
}

/// Returns the entity called `name` of `zone`, of the game itself for `None`.
#[track_caller]
pub(super) fn one_of(journey: &Journey, zone: Option<ZoneId>, name: &str) -> EntityId {
    let mut found = journey.called(name);
    found.retain(|one| journey.engine.world.zone_of(*one) == zone);
    match found.as_slice() {
        [one] => *one,
        found => panic!("{} `{name}` in {zone:?}, not one", found.len()),
    }
}

/// Plays in `zone`, which holds [`trees_and_a_lamp`]: the first tree is moved, the second
/// destroyed, the third lit, the lamp put out, and a cabin built under the third.
pub(super) fn play_in(journey: &mut Journey, zone: Option<ZoneId>) {
    let [moved, felled, lit, lamp] =
        ["Tree 1", "Tree 2", "Tree 3", "Lamp"].map(|name| one_of(journey, zone, name));
    journey.walk(moved, 10.0);
    let world = journey.world();
    assert!(world.despawn(felled));
    world.add_component(lit, Light::point()).expect("unlit");
    let out = world.remove_component::<Light>(lamp);
    assert!(out.is_ok(), "it was lit");
    let active = world.active_zone();
    world.set_active_zone(zone);
    let cabin = stand(world, "Cabin", 20.0);
    world.set_active_zone(active);
    assert!(world.set_parent(cabin, Some(lit)));
}

/// Fails unless `zone` is as [`play_in`] left it.
#[track_caller]
pub(super) fn assert_played(journey: &Journey, zone: Option<ZoneId>) {
    let world = &journey.engine.world;
    let [moved, lit, lamp, cabin] =
        ["Tree 1", "Tree 3", "Lamp", "Cabin"].map(|name| one_of(journey, zone, name));
    let felled = journey.called("Tree 2").into_iter();
    let felled = felled.filter(|one| world.zone_of(*one) == zone);
    assert_eq!(felled.count(), 0, "{zone:?}: it was destroyed");
    assert_eq!(journey.x(moved), 10.0, "{zone:?}");
    let lights = [moved, lit, lamp].map(|one| world.get::<Light>(one).is_some());
    assert_eq!(lights, [false, true, false], "{zone:?}");
    assert_eq!(world.get::<Parent>(cabin).map(|above| above.0), Some(lit));
    assert_eq!(world.get::<Transform>(cabin), Some(&placed(20.0)));
}

/// All that can be seen of one entity, by the identities a save keeps.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub(super) struct Seen {
    known: PersistentId,
    name: Option<String>,
    x: Option<f32>,
    zone: Option<ZoneId>,
    parent: Option<PersistentId>,
    is_lit: bool,
    traveller: Option<String>,
    /// Whom it aims at, alive or asleep; `None` inside for no one there.
    aims_at: Option<Option<PersistentId>>,
}

/// Returns all that can be seen of the entities of `journey`, by their identity.
pub(super) fn everyone(journey: &mut Journey) -> Vec<Seen> {
    let world = journey.world();
    let directory = world.directory();
    let aims = world.components().key_named("Aim");
    let see = |one: EntityId| {
        let aims = aims.filter(|key| world.row(one, *key).is_some());
        let name = world.get::<Name>(one);
        let traveller = world.get::<Traveller>(one);
        Seen {
            known: world.persistent_id(one).expect("alive"),
            name: name.map(|name| name.as_str().to_owned()),
            x: world.get::<Transform>(one).map(|place| place.translation.x),
            zone: world.zone_of(one),
            parent: (world.get::<Parent>(one)).and_then(|above| world.persistent_id(above.0)),
            is_lit: world.get::<Light>(one).is_some(),
            traveller: traveller.map(|traveller| traveller.name.clone()),
            aims_at: aims.map(|_| {
                let whom = aimed_at(world, one);
                let is_known = world.contains(whom) || world.is_asleep(whom);
                is_known.then(|| directory.id_of(whom)).flatten()
            }),
        }
    };
    let mut all: Vec<Seen> = world.iter_entities().map(see).collect();
    all.sort_by_key(|seen| seen.known);
    all
}

/// Where a game stands: everyone, its zones, the active one, and how many sleep.
pub(super) type Standing = (Vec<Seen>, Vec<ZoneState>, Option<ZoneId>, usize);

/// Returns where the game of `journey` stands.
pub(super) fn standing(journey: &mut Journey) -> Standing {
    let everyone = everyone(journey);
    let world = &journey.engine.world;
    let (active, asleep) = (world.active_zone(), world.asleep_count());
    (everyone, journey.states(), active, asleep)
}

/// Fails unless the game of `there` is the one `here` is: everyone, the zones, the active one.
#[track_caller]
pub(super) fn assert_same_game(there: &mut Journey, here: &mut Journey, context: &str) {
    let (seen, zones, active, _) = standing(there);
    let (expected, their_zones, their_active, _) = standing(here);
    assert_eq!(seen, expected, "{context}: everyone");
    assert_eq!(zones, their_zones, "{context}: the zones");
    assert_eq!(active, their_active, "{context}: the active zone");
}
