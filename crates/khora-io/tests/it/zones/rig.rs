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

//! A game over a project on disk, its levels held in memory for an author to edit.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::event::Channel;
use khora_core::math::Vec3;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::sync::LockExt;
use khora_data::ecs::{ComponentBundle, Name, Transform, Traveller, World};
use khora_data::scene::loading::LoadTicket;
use khora_data::scene::{
    lay_stamp, read_scene_file, SceneRecord, SleepSweep, StampSource, ZoneSheetRequest,
};
use khora_io::levels::LevelSource;
use khora_io::serialization::SerializationService;
use khora_io::zones::{ZoneRefused, ZoneStage, ZoneState};

use crate::stamped_project::{asset, Engine, StampedProject, TURRET};

/// Frames enough for a load to be read, landed, and read again when it was filed anew.
const SETTLE_FRAMES: usize = 12;

/// The levels' files, as their author edits them while the game runs.
#[derive(Default)]
pub(super) struct Files(Mutex<HashMap<AssetUUID, Vec<u8>>>);

impl Files {
    /// Writes `bytes` as the file of the level at `path`.
    pub(super) fn write(&self, path: &str, bytes: Vec<u8>) {
        self.0.lock_recovered().insert(asset(path), bytes);
    }

    pub(super) fn remove(&self, path: &str) {
        self.0.lock_recovered().remove(&asset(path));
    }

    /// Returns the bytes of the file of the level at `path`.
    pub(super) fn read(&self, path: &str) -> Vec<u8> {
        self.0.lock_recovered()[&asset(path)].clone()
    }

    /// Writes the level at `path` as `build` fills an empty world, stamps read from `stamps`.
    pub(super) fn author_with(
        &self,
        path: &str,
        stamps: Arc<Stamps>,
        build: impl FnOnce(&mut World),
    ) {
        let mut world = World::new();
        build(&mut world);
        let file = SerializationService::with_stamps(stamps)
            .save_world(&world, SerializationGoal::EditorInterchange)
            .unwrap_or_else(|error| panic!("`{path}` is saved: {error}"));
        self.write(path, file.to_bytes());
    }

    /// Writes the level at `path` as `build` fills an empty world.
    pub(super) fn author(&self, path: &str, build: impl FnOnce(&mut World)) {
        self.author_with(path, Arc::default(), build);
    }

    /// Edits the level at `path`, every identity kept.
    pub(super) fn edit(&self, path: &str, edit: impl FnOnce(&mut World)) {
        let file = SceneFile::from_bytes(&self.read(path)).expect("a scene file");
        self.author(path, |world| {
            let opened = SerializationService::new().load_world(&file, world);
            opened.unwrap_or_else(|error| panic!("`{path}` is opened: {error}"));
            edit(world);
        });
    }
}

impl LevelSource for Files {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        let file = self.0.lock_recovered().get(&id).cloned();
        file.ok_or_else(|| format!("nobody wrote the level {id}"))
    }
}

/// The stamps' files as an author read them when laying them in a level.
#[derive(Default)]
pub(super) struct Stamps(pub(super) HashMap<AssetUUID, SceneRecord>);

impl StampSource for Stamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let file = self.0.get(&id).cloned();
        file.ok_or_else(|| format!("no stamp {id}"))
    }
}

/// Spawns the entity `n` of a level, called `name`, standing at `x`.
pub(super) fn put(world: &mut World, n: u64, name: &str, x: f32) -> EntityId {
    let entity = stand(world, name, x);
    world.set_persistent_id(entity, PersistentId::authored(n));
    entity
}

/// Spawns an entity called `name` at `x`.
pub(super) fn stand(world: &mut World, name: &str, x: f32) -> EntityId {
    spawn(world, (placed(x), Name::new(name)))
}

fn spawn(world: &mut World, bundle: impl ComponentBundle) -> EntityId {
    world.spawn(bundle)
}

/// Returns a place at `x`.
pub(super) fn placed(x: f32) -> Transform {
    Transform::from_translation(Vec3::new(x, 0.0, 0.0))
}

/// Makes `entity` the traveller called `name`.
pub(super) fn make_traveller(world: &mut World, entity: EntityId, name: &str) {
    let name = name.to_owned();
    let known = world.add_component(entity, Traveller { name });
    known.expect("it was none");
}

/// Returns the zone the level at `path` opens as when it is given no name.
pub(super) fn zone_of_level(path: &str) -> ZoneId {
    ZoneId::of_level(asset(path))
}

/// Returns the entities of `world` called `name`.
pub(super) fn called(world: &World, name: &str) -> Vec<EntityId> {
    let named = |one: &EntityId| {
        let held = world.get::<Name>(*one);
        held.is_some_and(|held| held.as_str() == name)
    };
    world.iter_entities().filter(named).collect()
}

/// A game going through levels.
pub(super) struct Journey {
    pub(super) engine: Engine,
    pub(super) project: StampedProject,
    pub(super) levels: Arc<Files>,
    /// Whether the sheets filed wait: the zones left are held whole meanwhile.
    pub(super) sheets_wait: bool,
    /// Whether the searches of the ids no one names wait, once filed.
    pub(super) sweeps_wait: bool,
    /// How many of those searches were run.
    pub(super) sweeps_run: usize,
}

impl Journey {
    /// Returns a game that opened nothing yet.
    pub(super) fn new() -> Self {
        Self::over(StampedProject::new())
    }

    /// Returns a game over `project` that opened nothing yet.
    pub(super) fn over(project: StampedProject) -> Self {
        Self {
            engine: Engine::over(&project),
            project,
            levels: Arc::default(),
            sheets_wait: false,
            sweeps_wait: false,
            sweeps_run: 0,
        }
    }

    /// Returns a game whose levels at `paths` each hold three trees, at 1, 2 and 3.
    pub(super) fn with_woods(paths: &[&str]) -> Self {
        let journey = Self::new();
        for path in paths {
            journey.levels.author(path, |world| {
                for n in [1, 2, 3] {
                    put(world, n, &format!("Tree {n}"), n as f32);
                }
            });
        }
        journey
    }

    pub(super) fn world(&mut self) -> &mut World {
        &mut self.engine.world
    }

    /// Files the opening of the level at `path` as `zone`.
    pub(super) fn try_open(&mut self, zone: ZoneId, path: &str) -> Result<LoadTicket, ZoneRefused> {
        let (levels, stamps) = (self.levels.clone(), self.engine.library());
        let hub = self.engine.hub();
        hub.open_zone(&mut self.engine.world, zone, asset(path), levels, stamps)
    }

    /// Files the opening of the level at `path`, as the zone it gives its name to.
    #[track_caller]
    pub(super) fn open(&mut self, path: &str) -> LoadTicket {
        let opened = self.try_open(zone_of_level(path), path);
        opened.unwrap_or_else(|refused| panic!("`{path}` opens: {refused:?}"))
    }

    /// Opens the level at `path` as `zone`, and waits for it.
    #[track_caller]
    pub(super) fn arrive_as(&mut self, zone: ZoneId, path: &str) {
        let ticket = self.try_open(zone, path);
        let ticket = ticket.unwrap_or_else(|refused| panic!("`{path}` opens: {refused:?}"));
        self.settle();
        self.engine.assert_landed(ticket);
        assert_eq!(self.stage(zone), Some(ZoneStage::Open));
    }

    /// Opens the level at `path`, and waits for it.
    #[track_caller]
    pub(super) fn arrive(&mut self, path: &str) {
        self.arrive_as(zone_of_level(path), path);
    }

    /// Asks for `zone` to be closed; returns whether it was there to close.
    pub(super) fn close(&mut self, zone: ZoneId) -> bool {
        let (hub, stamps) = (self.engine.hub(), self.engine.library());
        hub.close_zone(&mut self.engine.world, zone, stamps)
    }

    /// Closes `zone`, and waits for it to be gone.
    #[track_caller]
    pub(super) fn leave_zone(&mut self, zone: ZoneId) {
        assert!(self.close(zone), "{zone:?} is there to close");
        self.settle();
        let stage = self.stage(zone);
        assert!(
            matches!(stage, Some(ZoneStage::Closed { .. })),
            "left, {zone:?} is {stage:?}"
        );
        let entities = self.engine.world.iter_entities();
        let mut zones = entities.map(|one| self.engine.world.zone_of(one));
        assert!(zones.all(|of| of != Some(zone)), "nothing of it is there");
    }

    /// Closes the zone of the level at `path`, and waits for it to be gone.
    #[track_caller]
    pub(super) fn leave(&mut self, path: &str) {
        self.leave_zone(zone_of_level(path));
    }

    /// Plays one frame, and the work it filed behind it.
    pub(super) fn frame(&mut self) {
        self.engine.frame();
        if !self.sheets_wait {
            for request in self.sheets_filed() {
                // One that cannot be written says so itself.
                let _ = request.sheet.write();
            }
        }
        if !self.sweeps_wait {
            for sweep in self.sweeps_filed() {
                sweep.run();
                self.sweeps_run += 1;
            }
        }
    }

    /// Takes the searches filed to be run.
    pub(super) fn sweeps_filed(&self) -> Vec<SleepSweep> {
        let filed = self.engine.runtime.resources.get::<Channel<SleepSweep>>();
        filed.map(Channel::drain).unwrap_or_default()
    }

    /// Lays a checkpoint of the world as it is.
    pub(super) fn lay_a_checkpoint(&mut self) {
        let checkpoints = self.engine.checkpoints();
        let laid = checkpoints.lay(&mut self.engine.world);
        laid.expect("few are laid");
    }

    /// Goes back to the checkpoint laid last, and waits for it.
    #[track_caller]
    pub(super) fn go_back(&mut self) {
        let checkpoints = self.engine.checkpoints();
        assert!(checkpoints.go_back(&mut self.engine.world));
        self.settle();
        assert!(!checkpoints.is_returning());
    }

    /// Takes the sheets filed to be written.
    pub(super) fn sheets_filed(&self) -> Vec<ZoneSheetRequest> {
        let filed = self.engine.runtime.resources.get();
        let filed: &Channel<ZoneSheetRequest> = filed.expect("installed with the hub");
        filed.drain()
    }

    /// Plays frames until what was asked is done.
    pub(super) fn settle(&mut self) {
        for _ in 0..SETTLE_FRAMES {
            self.frame();
        }
    }

    pub(super) fn states(&self) -> Vec<ZoneState> {
        self.engine.hub().zones().states()
    }

    /// Returns where `zone` stands, `None` for one never opened.
    pub(super) fn stage(&self, zone: ZoneId) -> Option<ZoneStage> {
        let states = self.states().into_iter();
        let mut found = states.filter(|state| state.zone == zone);
        let state = found.next()?;
        assert!(found.next().is_none(), "{zone:?} is listed once");
        Some(state.stage)
    }

    /// Returns the entities called `name`.
    pub(super) fn called(&self, name: &str) -> Vec<EntityId> {
        called(&self.engine.world, name)
    }

    /// Returns the one entity called `name`.
    #[track_caller]
    pub(super) fn the(&self, name: &str) -> EntityId {
        match self.called(name).as_slice() {
            [one] => *one,
            found => panic!("{} entities are called `{name}`, not one", found.len()),
        }
    }

    /// Returns the entity called `name` in `zone`.
    #[track_caller]
    pub(super) fn the_one_of(&self, zone: ZoneId, name: &str) -> EntityId {
        let mut found = self.called(name);
        found.retain(|one| self.engine.world.zone_of(*one) == Some(zone));
        match found.as_slice() {
            [one] => *one,
            found => panic!("{} `{name}` in {zone:?}, not one", found.len()),
        }
    }

    /// Returns where `entity` stands along x, under its parent.
    #[track_caller]
    pub(super) fn x(&self, entity: EntityId) -> f32 {
        let place = self.engine.world.get::<Transform>(entity);
        place.expect("placed").translation.x
    }

    /// Moves `entity` to `x` under its parent.
    #[track_caller]
    pub(super) fn walk(&mut self, entity: EntityId, x: f32) {
        assert!(self.world().set_component(entity, placed(x)));
    }

    /// Returns the project's stamp at `path`, as an author lays it in a level.
    pub(super) fn stamps(&self, path: &str) -> Arc<Stamps> {
        let file = SceneFile::from_bytes(&self.project.read(path)).expect("a stamp's file");
        let record = read_scene_file(&file).expect("the stamp reads");
        Arc::new(Stamps(HashMap::from([(asset(path), record)])))
    }

    /// Writes the level at `path` holding a turret's imprint, and returns the root's identity
    /// in the level.
    pub(super) fn author_a_turret(&self, path: &str) -> PersistentId {
        let stamps = self.stamps(TURRET);
        let mut root = None;
        self.levels.author_with(path, stamps.clone(), |world| {
            let laid = lay_stamp(world, asset(TURRET), &*stamps).expect("the turret is laid");
            root = world.persistent_id(laid);
        });
        root.expect("the root lives")
    }
}
