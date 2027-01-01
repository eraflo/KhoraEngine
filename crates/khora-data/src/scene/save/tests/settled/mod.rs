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

//! Bodies saved asleep, loaded over what stands under them today: asleep still when nothing of
//! it changed, awake when anything did.

mod guests;
mod imprints;
mod levels;
mod missing_levels;
mod motions;
mod notes;
mod stamps;
mod zones_left;

use std::sync::Arc;

use khora_core::math::Vec3;

use super::super::{read_save_file, write_game, GameToSave, OpenZone, SaveRecord};
use super::{asset, at, edited, level, opened, placed, put, zone, HOUSE};
use super::{prepare_save_with, AssetUUID, BTreeMap, EntityId, SceneFile, SceneRecord, World};
use super::{CompactEncoding, GameToOpen, GameZones, Identity, LevelSource, SaveFile, SheetKey};
use super::{ReportEntry, ZoneId};
use crate::ecs::{BodyMotion, BodyOrigin, Name, RigidBody};
use crate::scene::{
    capture_subtree, capture_world, collapse, expand, lay_stamp, prepare_zone_with,
    write_scene_file, Away, Directives, StampSource, ZoneOpening, ZoneSheet,
};

/// The levels of zones 1 and 2, open, then of zone 3.
const LEVELS: [&str; 3] = [
    "levels/cellar.kscene",
    "levels/attic.kscene",
    "levels/barn.kscene",
];

/// A stamp of a lone entity.
pub(super) const SHELF: &str = "stamps/shelf.kstamp";

/// A stamp that holds a shelf.
const RACK: &str = "stamps/rack.kstamp";

/// A stamp nothing is laid from.
const SPARE: &str = "stamps/spare.kstamp";

/// Returns the level of the zone of number `n`.
pub(super) fn level_of(n: u64) -> &'static str {
    let at = usize::try_from(n - 1).expect("a small number");
    LEVELS[at]
}

/// The files of a project, as its author has them at one moment.
#[derive(Debug, Clone, Default)]
pub(super) struct Files {
    pub(super) levels: BTreeMap<AssetUUID, SceneRecord>,
    stamps: BTreeMap<AssetUUID, SceneRecord>,
    /// What the studio says of old saves, when it says anything.
    pub(super) directives: Option<String>,
}

impl StampSource for Files {
    fn stamp(&self, stamp: AssetUUID) -> Result<SceneRecord, String> {
        let file = self.stamps.get(&stamp).cloned();
        file.ok_or_else(|| format!("no stamp {stamp}"))
    }
}

impl LevelSource for Files {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        let level = self.levels.get(&id);
        let level = level.ok_or_else(|| format!("no level {id}"))?;
        Ok(file(level).to_bytes())
    }

    fn level_named(&self, name: &str) -> Option<AssetUUID> {
        let named = asset(name);
        self.levels.contains_key(&named).then_some(named)
    }

    fn directives(&self) -> Result<Directives, String> {
        let text = self.directives.as_deref();
        text.map_or_else(|| Ok(Directives::default()), Directives::parse)
    }
}

impl Files {
    /// Returns a house and a level for each zone, all as [`yard`], and the stamps.
    pub(super) fn new() -> Self {
        let mut files = Self::default();
        for path in LEVELS.into_iter().chain([HOUSE]) {
            files.levels.insert(asset(path), yard());
        }
        for path in [SHELF, SPARE] {
            let lone = level(|world| {
                put(world, 1, "Shelf", 0.0);
            });
            files.stamps.insert(asset(path), lone);
        }
        let mut world = World::new();
        let rack = put(&mut world, 1, "Rack", 0.0);
        let shelf = lay_stamp(&mut world, asset(SHELF), &files).expect("it is laid");
        assert!(world.set_parent(shelf, Some(rack)));
        let record = capture_subtree(&world, rack).expect("it captures");
        let record = collapse(&record, &files).expect("it links to the shelf");
        assert_eq!(record.imprints.len(), 1);
        files.stamps.insert(asset(RACK), record);
        files
    }

    /// Returns these files, a rack in the level `path` too.
    pub(super) fn with_a_rack_in(mut self, path: &str) -> Self {
        let mut world = opened(&self.levels[&asset(path)]);
        lay_stamp(&mut world, asset(RACK), &self).expect("it is laid");
        let record = capture_world(&world).expect("it captures");
        let record = collapse(&record, &self).expect("it links to the rack");
        assert_eq!(record.imprints.len(), 1);
        self.levels.insert(asset(path), record);
        self
    }

    /// Returns these files, the entity `n` of the level or stamp `path` called otherwise.
    fn renaming(&self, path: &str, n: u64) -> Self {
        self.editing(path, |world| {
            let one = at(world, n);
            assert!(world.set_component(one, Name::new("Renamed")));
        })
    }

    /// Returns these files, the level or stamp `path` as `edit` leaves it.
    pub(super) fn editing(&self, path: &str, edit: impl FnOnce(&mut World)) -> Self {
        let mut files = self.clone();
        let id = asset(path);
        let record = match files.levels.get_mut(&id) {
            Some(level) => level,
            None => files.stamps.get_mut(&id).expect("there is such a file"),
        };
        let expanded = expand(record, self).expect("its stamps are there");
        *record = collapse(&edited(&expanded, edit), self).expect("it links to its stamps");
        files
    }

    /// Returns these files, but the stamp `path`.
    fn lacking(&self, path: &str) -> Self {
        let mut files = self.clone();
        assert!(files.stamps.remove(&asset(path)).is_some());
        files
    }

    /// Returns the file of the game's own level, when it has one.
    fn house(&self) -> Option<SceneFile> {
        self.levels.get(&asset(HOUSE)).map(file)
    }
}

/// Returns the scene file `record` is written to.
fn file(record: &SceneRecord) -> SceneFile {
    write_scene_file(record, &CompactEncoding).expect("the level is written")
}

/// Returns a level of a floor, 1, and of a crate a body moves, 2.
fn yard() -> SceneRecord {
    level(|world| {
        put(world, 1, "Floor", 0.0);
        let crate_ = put(world, 2, "Crate", 1.0);
        world.add_component(crate_, body()).expect("it had none");
    })
}

/// Returns a body whose motion a save keeps, still or not: its author throws it.
pub(super) fn body() -> RigidBody {
    RigidBody {
        origin: BodyOrigin::Read,
        initial_velocity: Vec3::new(1.0, 0.0, 0.0),
        ..RigidBody::new_dynamic(8.0)
    }
}

/// A running game, and the files it reads.
pub(super) struct Game {
    pub(super) files: Files,
    /// The file of its own level, as it started from it.
    house: Option<SceneFile>,
    pub(super) world: World,
    pub(super) zones: GameZones,
    /// What its load said, when it was loaded.
    pub(super) said: Vec<ReportEntry>,
}

impl Game {
    /// Starts a game over `files`, zones 1 and 2 open and zone 3 left, every body asleep.
    pub(super) fn start(files: &Files) -> Self {
        let mut game = Self::in_the_house(files);
        for n in [3, 1, 2] {
            game.open(n);
        }
        game.settle();
        game.leave(3);
        game
    }

    /// Starts a game over `files`, no zone open.
    pub(super) fn in_the_house(files: &Files) -> Self {
        let house = files.levels.get(&asset(HOUSE));
        let house = house.map(|house| expand(house, files).expect("its stamps are there"));
        Self {
            files: files.clone(),
            house: files.house(),
            world: house.map_or_else(World::new, |house| opened(&house)),
            zones: GameZones::default(),
            said: Vec::new(),
        }
    }

    /// Loads `save` over `files`, without the stamps `without`.
    #[track_caller]
    pub(super) fn load(save: &SceneFile, files: &Files, without: &[&str]) -> Self {
        let mut world = World::new();
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let house = files.house();
        let game = GameToOpen {
            save,
            level: house.as_ref().map(|house| (asset(HOUSE), house)),
            levels: files,
            without: &without.iter().map(|path| asset(path)).collect::<Vec<_>>(),
        };
        let read = prepare_save_with(&catalog, hold, game, files);
        let (prepared, mut said, zones) = read.unwrap_or_else(|why| panic!("it loads: {why:?}"));
        said.extend(prepared.commit(&mut world, Identity::Keep).report.entries);
        Self {
            files: files.clone(),
            house,
            world,
            zones,
            said,
        }
    }

    /// Opens the zone of number `n`, over what it kept when it was left.
    #[track_caller]
    pub(super) fn open(&mut self, n: u64) {
        self.open_as(zone(n), level_of(n));
    }

    /// Opens the level `path` as `zone`, over what it kept when it was left.
    #[track_caller]
    pub(super) fn open_as(&mut self, zone: ZoneId, path: &str) {
        let level = asset(path);
        let file = Arc::new(file(&self.files.levels[&level]));
        let away = self.zones.who_is_away();
        let sheet = self.zones.closed.get(&zone).cloned();
        let (catalog, hold) = (self.world.load_catalog(), self.world.hold_reservations());
        let opening = ZoneOpening {
            zone,
            level,
            file: &file,
            sheet: sheet.as_deref(),
            had: &self.zones.met,
            directory: &self.zones.tell(self.world.directory(), &away),
            away: &away,
            levels: &self.files,
            without: &self.zones.without,
        };
        let read = prepare_zone_with(&catalog, hold, opening, &self.files);
        let (prepared, _) = read.unwrap_or_else(|why| panic!("{zone:?} opens: {why}"));
        let brought = prepared.away.clone();
        prepared.commit(&mut self.world, Identity::Keep);
        self.zones.note_landed(zone, &brought);
        self.zones.open.push(OpenZone { zone, level, file });
    }

    /// Leaves the zone of number `n`, its sheet not written yet.
    #[track_caller]
    pub(super) fn leave(&mut self, n: u64) {
        let zone = zone(n);
        let at = self.zones.open.iter().position(|open| open.zone == zone);
        let OpenZone { level, file, .. } = self.zones.open.remove(at.expect("it is open"));
        let back = Away::back_home(&self.zones.away, &self.world, zone);
        self.zones.away = Away::but_home(&self.zones.away, &self.world, zone);
        let gone = self.world.take_zone_out(zone);
        let (stamps, directory) = (Arc::new(self.files.clone()), self.world.directory());
        let sheet = ZoneSheet::of(&gone, level, file, stamps, directory).with_back(back);
        self.zones.closed.insert(zone, Arc::new(sheet));
    }

    /// Has every body in the world fall asleep where it is.
    pub(super) fn settle(&mut self) {
        let bodies: Vec<EntityId> = self.world.iter_entities().collect();
        for one in bodies {
            if self.world.get::<RigidBody>(one).is_none() {
                continue;
            }
            let motion = BodyMotion {
                asleep: true,
                ..self.world.get(one).copied().unwrap_or_default()
            };
            if !self.world.set_component(one, motion) {
                let added = self.world.add_component(one, motion);
                added.expect("it had no motion");
            }
        }
    }

    /// Returns the file the game is saved to.
    #[track_caller]
    pub(super) fn save(&mut self) -> SceneFile {
        let game = GameToSave {
            world: &self.world.photo(),
            level: self.house.as_ref().map(|house| (asset(HOUSE), house)),
            zones: &self.zones,
            levels: &self.files,
        };
        let written = write_game(game, &CompactEncoding, &self.files);
        written.unwrap_or_else(|why| panic!("it saves: {why:?}")).0
    }

    /// Returns the bodies of the zone of number `n`, of none for 0.
    #[track_caller]
    fn bodies(&self, n: u64) -> Vec<EntityId> {
        let place = (n > 0).then(|| zone(n));
        let bodies = self.world.iter_entities();
        let bodies: Vec<_> = bodies
            .filter(|one| self.world.get::<RigidBody>(*one).is_some())
            .filter(|one| self.world.zone_of(*one) == place)
            .collect();
        assert!(!bodies.is_empty(), "no body in place {n}");
        bodies
    }

    /// Returns whether the bodies of the zone of number `n`, of none for 0, are asleep: all or
    /// not one.
    #[track_caller]
    pub(super) fn is_asleep(&self, n: u64) -> bool {
        let bodies = self.bodies(n).into_iter();
        let motions = bodies.map(|one| {
            let motion = self.world.get::<BodyMotion>(one);
            motion.expect("a save keeps its motion").asleep
        });
        let mut motions: Vec<bool> = motions.collect();
        motions.dedup();
        let [is_asleep] = motions[..] else {
            panic!("some bodies of place {n} are asleep, others not");
        };
        is_asleep
    }

    /// Returns which of the house, zone 1 and zone 2 have their bodies asleep.
    #[track_caller]
    pub(super) fn asleep(&self) -> [bool; 3] {
        [0, 1, 2].map(|n| self.is_asleep(n))
    }
}

/// Every place open has its bodies asleep.
pub(super) const ALL_ASLEEP: [bool; 3] = [true; 3];

/// Every place open has its bodies awake.
pub(super) const ALL_AWAKE: [bool; 3] = [false; 3];

/// Returns the sheet of `save` that `key` names, decoded.
#[track_caller]
pub(super) fn sheet(save: &SaveFile, key: SheetKey) -> SaveRecord {
    let sheet = save.sheet(key).expect("it has one");
    read_save_file(sheet).expect("it reads")
}
