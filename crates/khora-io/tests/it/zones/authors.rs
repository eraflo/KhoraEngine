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

//! What authors change of the levels between a save and its load, and what the game says of it.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::sync::LockExt;
use khora_data::ecs::{Children, Name, Parent, World};
use khora_data::scene::record::{LoadReport, ReportKind};
use khora_io::levels::LevelSource;
use khora_io::serialization::SerializationService;

use super::rig::{make_traveller, put, zone_of_level, Files, Journey, Stamps};
use super::saved::{another, parts, try_load};

/// Returns the entity `n` of the level `world` holds.
#[track_caller]
pub(super) fn authored(world: &World, n: u64) -> EntityId {
    let one = world.entity_with_id(PersistentId::authored(n));
    one.unwrap_or_else(|| panic!("the level has no entity {n}"))
}

/// Renames the entity `n` of the level `world` holds to `name`.
#[track_caller]
pub(super) fn retitle(world: &mut World, n: u64, name: &str) {
    let one = authored(world, n);
    assert!(world.set_component(one, Name::new(name)));
}

/// Returns what the entity `n` of the level at `path` is known by in the game, if it does not
/// travel.
pub(super) fn known_in(path: &str, n: u64) -> PersistentId {
    PersistentId::within(zone_of_level(path).as_id(), PersistentId::authored(n))
}

/// Returns what the traveller called `name` is known by.
pub(super) fn traveller(name: &str) -> PersistentId {
    PersistentId::named(&format!("traveller:{name}"))
}

/// Puts the player of a level, 9, in it, at 5.
pub(super) fn put_player(world: &mut World) -> EntityId {
    let player = put(world, 9, "Player", 5.0);
    make_traveller(world, player, "player");
    player
}

/// Writes the level at `path` as `edit` leaves it, every identity kept, for `goal`; its imprints
/// stay links to `stamps`.
pub(super) fn edit_with(
    levels: &Files,
    path: &str,
    (stamps, goal): (Arc<Stamps>, SerializationGoal),
    edit: impl FnOnce(&mut World),
) {
    let file = SceneFile::from_bytes(&levels.read(path)).expect("a scene file");
    let service = SerializationService::with_stamps(stamps);
    let mut world = World::new();
    let opened = service.load_world(&file, &mut world);
    opened.unwrap_or_else(|error| panic!("`{path}` is opened: {error}"));
    edit(&mut world);
    let file = service.save_world(&world, goal).expect("it is saved");
    levels.write(path, file.to_bytes());
}

/// Returns another run of the game of `journey`, `save` loaded in it, and what the load adapted.
#[track_caller]
pub(super) fn reloaded(
    journey: &Journey,
    save: &SceneFile,
    own: Option<&str>,
) -> (Journey, LoadReport) {
    let mut again = another(journey);
    let report = try_load(&mut again, save, own);
    let report = report.unwrap_or_else(|error| panic!("the game loads: {error}"));
    (again, report)
}

/// Opens the level at `path`, and returns what the opening adapted.
#[track_caller]
pub(super) fn arrive_told(journey: &mut Journey, path: &str) -> LoadReport {
    let ticket = journey.open(path);
    journey.settle();
    let outcome = journey.engine.hub().take_outcome(ticket);
    let report = outcome.expect("it landed or was refused");
    report.unwrap_or_else(|error| panic!("`{path}` opens: {error}"))
}

/// Returns on whom `report` says something of `kind`, in order, once for each time.
pub(super) fn told(report: &LoadReport, kind: impl Fn(&ReportKind) -> bool) -> Vec<PersistentId> {
    let entries = report.entries.iter().filter(|entry| kind(&entry.kind));
    let mut whom: Vec<_> = entries.filter_map(|entry| entry.entity).collect();
    whom.sort_unstable();
    whom
}

/// Returns on whom `report` says the author and the player disagreed.
pub(super) fn disagreed(report: &LoadReport) -> Vec<PersistentId> {
    told(report, |kind| *kind == ReportKind::BothChanged)
}

/// Returns on whom `report` says something could not be read.
pub(super) fn not_loaded(report: &LoadReport) -> Vec<PersistentId> {
    told(report, |kind| matches!(kind, ReportKind::NotLoaded { .. }))
}

/// Returns everyone the save `file` keeps as their level had them, being away from it.
#[track_caller]
pub(super) fn kept_away(file: &SceneFile) -> BTreeSet<PersistentId> {
    let save = parts(file);
    let ids = save.away.iter().flat_map(|away| &away.ids);
    ids.copied().collect()
}

/// Returns the name of the entity known as `known`.
#[track_caller]
pub(super) fn name_of(journey: &Journey, known: PersistentId) -> String {
    let name = journey.engine.name(known);
    name.unwrap_or_else(|| panic!("nobody named is known as {known:?}"))
}

/// Returns the entity known as `known`.
#[track_caller]
pub(super) fn live(journey: &Journey, known: PersistentId) -> EntityId {
    let one = journey.engine.live(known);
    one.unwrap_or_else(|| panic!("nobody alive is known as {known:?}"))
}

/// Returns whom `one` hangs from, if from anyone.
pub(super) fn above(journey: &Journey, one: EntityId) -> Option<EntityId> {
    let parent = journey.engine.world.get::<Parent>(one);
    parent.map(|parent| parent.0)
}

/// Returns those that hang from `one`, in order.
pub(super) fn beneath(journey: &Journey, one: EntityId) -> Vec<EntityId> {
    let children = journey.engine.world.get::<Children>(one);
    children.map_or_else(Vec::new, |children| children.0.clone())
}

/// Takes `one` to `zone`, the game itself for `None`, with all beneath it.
#[track_caller]
pub(super) fn carry(journey: &mut Journey, one: EntityId, zone: Option<ZoneId>) {
    let world = journey.world();
    assert!(world.set_parent(one, None), "it is let go");
    assert!(world.move_to_zone(one, zone), "it goes to {zone:?}");
}

/// The levels' files, and which were read, in order.
pub(super) struct Reading {
    files: Arc<Files>,
    read: Mutex<Vec<AssetUUID>>,
}

impl Reading {
    /// Returns the levels of `journey`, none read yet.
    pub(super) fn of(journey: &Journey) -> Arc<Self> {
        Arc::new(Self {
            files: Arc::clone(&journey.levels),
            read: Mutex::default(),
        })
    }

    /// Returns how many times each of `levels` was read, and forgets it.
    pub(super) fn take<const N: usize>(&self, levels: [AssetUUID; N]) -> [usize; N] {
        let read = std::mem::take(&mut *self.read.lock_recovered());
        levels.map(|level| read.iter().filter(|one| **one == level).count())
    }
}

impl LevelSource for Reading {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        self.read.lock_recovered().push(id);
        self.files.level(id)
    }
}
