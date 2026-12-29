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

//! A project of stamps on disk, and an engine whose live imprints follow its
//! files: its frames are played by hand, as the scheduler runs them.

use std::path::Path;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::event::Channel;
use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::math::Vec3;
use khora_core::problems::{Problem, ProblemSource, Problems};
use khora_core::scene::SceneFile;
use khora_core::Runtime;
use khora_data::ecs::{Name, Observer, SystemContext, Transform, World};
use khora_data::scene::loading::{
    LoadKind, LoadTicket, SceneLoadRequest, SceneLoading, SceneSource,
};
use khora_data::scene::{
    apply, capture_subtree, collapse, lay_stamp, lay_stamp_at, write_scene_file, CompactEncoding,
    FollowRequest, Identity, LaidStamps, SceneRecord, StampLibrary, StampRevisions, StampSource,
};
use khora_data::AssetStore;
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_io::checkpoints::{install_checkpoints, CheckpointHub};
use khora_io::scene_loads::{install_scene_loading, SceneLoadHub};
use khora_io::serialization::{ReaderStamps, SerializationService};
use khora_telemetry::MetricsRegistry;

use super::assets_requested_off_the_frame::data_system;
use super::stamp_scenes::{entity, id, turret, Turret};

/// The turret stamp's file, under the project's assets.
pub(super) const TURRET: &str = "stamps/turret.kstamp";

/// The file of the tower stamp, which holds a turret.
pub(super) const TOWER: &str = "stamps/tower.kstamp";

/// Frames enough for a changed file to be heard, followed, and followed again
/// when a first follow was filed anew.
const SETTLE_FRAMES: usize = 12;

/// Returns the id of the asset at `path`.
pub(super) fn asset(path: &str) -> AssetUUID {
    AssetUUID::new_v5(path)
}

/// Returns `stamp` as `edit` leaves it, every id kept.
pub(super) fn edited(stamp: &SceneRecord, edit: impl FnOnce(&mut World)) -> SceneRecord {
    let mut world = World::new();
    apply(&mut world, stamp, Identity::Keep).expect("the stamp opens");
    edit(&mut world);
    let root = entity(&world, stamp.entities[0]);
    capture_subtree(&world, root).expect("the edited stamp captures")
}

/// Renames the entity `named` of `world` to `name`.
pub(super) fn rename(world: &mut World, named: PersistentId, name: &str) {
    let named = entity(world, named);
    world.get_mut::<Name>(named).expect("named").0 = name.to_owned();
}

/// A project on disk holding a turret stamp, and a tower stamp with a turret in it.
pub(super) struct StampedProject {
    dir: tempfile::TempDir,
    pub(super) turret: Turret,
    /// The root of the tower's turret, by its id in the tower stamp.
    pub(super) nested: PersistentId,
}

impl StampedProject {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temporary project");
        let turret = turret();
        write_file(dir.path(), TURRET, &stamp_bytes(&turret.record));
        let source = ReaderStamps::new(open(dir.path()).reader());
        let mut world = World::new();
        let tower = world.spawn((Transform::identity(), Name::new("Tower")));
        world.mark_authored(tower).expect("authored");
        let nested =
            lay_stamp(&mut world, asset(TURRET), &source).expect("the tower holds a turret");
        world.set_parent(nested, Some(tower));
        let record = capture_subtree(&world, tower).expect("the tower captures");
        let record = collapse(&record, &source).expect("the tower links to its turret");
        assert_eq!(record.imprints.len(), 1, "the tower's turret is a link");
        write_file(dir.path(), TOWER, &stamp_bytes(&record));
        Self {
            nested: id(&world, nested),
            dir,
            turret,
        }
    }

    /// Writes `bytes` as the file at `relative`.
    pub(super) fn write(&self, relative: &str, bytes: &[u8]) {
        write_file(self.dir.path(), relative, bytes);
    }

    /// Returns the bytes of the file at `relative`.
    pub(super) fn read(&self, relative: &str) -> Vec<u8> {
        std::fs::read(self.dir.path().join("assets").join(relative)).expect("the file reads")
    }
}

/// Returns `record` as a stamp's file holds it.
pub(super) fn stamp_bytes(record: &SceneRecord) -> Vec<u8> {
    write_scene_file(record, &CompactEncoding)
        .expect("the stamp writes")
        .to_bytes()
}

/// Writes `bytes` at `relative` under the assets of the project at `root`.
fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join("assets").join(relative);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, bytes).expect("the file is written");
}

/// Returns the asset service over the files of the project at `root`.
fn open(root: &Path) -> AssetService {
    let guard = khora_io::trust::FileGuard::new(
        root,
        khora_io::trust::Trust::Project,
        khora_io::trust::Refusals::detached(),
    );
    AssetService::open_loose_files(
        root,
        &AssetIdRegistry::load_or_unread(&guard),
        Arc::new(MetricsRegistry::new()),
    )
    .expect("the project opens")
}

/// A world, and a runtime wired as the engine wires the scene loads, the
/// checkpoints and the stamps of a project.
pub(super) struct Engine {
    pub(super) world: World,
    pub(super) runtime: Runtime,
    reserve: Reserve,
    problems: Arc<Problems>,
    assets: Arc<Mutex<AssetService>>,
    /// The project's stamps, as whoever lays, loads or saves reads them.
    stamps: Arc<LaidStamps>,
}

impl Engine {
    /// An engine over `project`, its world empty.
    pub(super) fn over(project: &StampedProject) -> Self {
        let service = open(project.dir.path());
        let source = Arc::new(ReaderStamps::new(service.reader()));
        let assets = Arc::new(Mutex::new(service));
        let (reserve, problems) = (Reserve::new(), Arc::new(Problems::default()));
        let mut runtime = Runtime::new();
        runtime.resources.insert(reserve.clone());
        runtime.resources.insert(Arc::clone(&problems));
        runtime.resources.insert(AssetStore::new());
        runtime.services.insert(Arc::clone(&assets));
        install_scene_loading(&mut runtime);
        install_checkpoints(&mut runtime);
        let revisions = runtime
            .resources
            .get::<Arc<StampRevisions>>()
            .cloned()
            .expect("`install_scene_loading` holds the revisions the imprints are laid from");
        let stamps = Arc::new(LaidStamps { source, revisions });
        let library: Arc<dyn StampSource + Send + Sync> = Arc::clone(&stamps) as _;
        runtime.resources.insert(StampLibrary(library));
        Self {
            world: World::new(),
            runtime,
            reserve,
            problems,
            assets,
            stamps,
        }
    }

    pub(super) fn library(&self) -> Arc<dyn StampSource + Send + Sync> {
        Arc::clone(&self.stamps) as _
    }

    /// Returns the service scenes and games are saved with.
    pub(super) fn serialization(&self) -> SerializationService {
        SerializationService::with_stamps(self.library())
    }

    /// Lays the stamp at `path` in the world, and returns its root's id.
    pub(super) fn lay(&mut self, path: &str) -> PersistentId {
        let root = lay_stamp(&mut self.world, asset(path), &*self.stamps)
            .unwrap_or_else(|error| panic!("`{path}` is laid: {error:?}"));
        id(&self.world, root)
    }

    /// Lays the stamp at `path` as a script's spawn does, at an entity reserved for it.
    pub(super) fn lay_in_play(&mut self, path: &str) {
        let root = self.world.reserver().reserve();
        lay_stamp_at(&mut self.world, root, asset(path), &*self.stamps)
            .unwrap_or_else(|error| panic!("`{path}` is laid in play: {error:?}"));
    }

    /// Announces that the file at `path` changed, as the editor's watch does.
    pub(super) fn announce(&self, path: &str) {
        (self.assets.lock().expect("the asset service")).invalidate(&asset(path));
    }

    /// Files `kind` into the world, as a host does.
    pub(super) fn file(&mut self, kind: LoadKind) -> LoadTicket {
        let stamps = self.library();
        self.hub().file(&mut self.world, kind, stamps)
    }

    /// Asserts the load filed as `ticket` landed without an error.
    pub(super) fn assert_landed(&self, ticket: LoadTicket) {
        match self.hub().take_outcome(ticket) {
            Some(Ok(_)) => {}
            Some(Err(error)) => panic!("the load failed: {error}"),
            None => panic!("the load is still in flight"),
        }
    }

    /// Returns the hub the checkpoints of the world are laid with.
    pub(super) fn checkpoints(&self) -> Arc<CheckpointHub> {
        (self.runtime.resources.get::<Arc<CheckpointHub>>())
            .cloned()
            .expect("`install_checkpoints` installs the hub")
    }

    /// Returns the hub the scene loads are filed with.
    pub(super) fn hub(&self) -> Arc<SceneLoadHub> {
        (self.runtime.resources.get::<Arc<SceneLoadHub>>())
            .cloned()
            .expect("`install_scene_loading` installs the hub")
    }

    /// Prepares the scene loads filed, off the frame: staged, not yet received.
    pub(super) fn prepare_loads(&self) -> Staging {
        let requests = (self.runtime.resources.get::<Channel<SceneLoadRequest>>())
            .expect("`install_scene_loading` installs the load requests");
        let loading = (self.runtime.resources.get::<Arc<dyn SceneLoading>>())
            .expect("`install_scene_loading` installs who prepares the loads");
        let mut staging = Staging::new();
        for request in requests.drain() {
            let (prepared, lease) = loading.prepare_leased(request);
            match lease {
                Some(lease) => staging.stage_while(vec![prepared], lease),
                None => staging.stage(vec![prepared]),
            }
        }
        staging
    }

    /// Prepares the follows filed, off the frame: staged, not yet received.
    pub(super) fn prepare_follows(&self) -> Staging {
        let requests = (self.runtime.resources.get::<Channel<FollowRequest>>())
            .expect("`install_scene_loading` installs the follow requests");
        let mut staging = Staging::new();
        for request in requests.drain() {
            let prepared = request.prepare();
            let lease = prepared.lease();
            staging.stage_while(vec![prepared], lease);
        }
        staging
    }

    /// Hands `staging` to the engine, as a frame start does.
    pub(super) fn receive(&self, staging: Staging) {
        self.reserve.receive(staging);
    }

    /// The frame's part on the frame: its boundary, then the asset reload.
    pub(super) fn on_the_frame(&mut self) {
        for name in ["scene_intake", "imprint_follow", "asset_reload"] {
            self.run(name);
        }
        self.world.release_unspent();
    }

    /// One frame, and the work it filed prepared behind it.
    pub(super) fn frame(&mut self) {
        self.on_the_frame();
        self.receive(self.prepare_loads());
        self.receive(self.prepare_follows());
    }

    /// Frames until what changed was heard and followed.
    pub(super) fn settle(&mut self) {
        for _ in 0..SETTLE_FRAMES {
            self.frame();
        }
    }

    fn run(&mut self, name: &'static str) {
        let observer = Observer::DataSystem(name);
        let ctx = SystemContext {
            since: self.world.observer_last_seen(observer),
            resumed: self.world.observer_resumes(observer),
            scope: None,
        };
        let tick = self.world.begin_run();
        (data_system(name).run)(&mut self.world, &self.runtime, &mut OutputDeck::new(), ctx);
        self.world.note_observer_run(observer, tick);
        self.world.end_run();
    }

    /// Returns what the engine reports of the stamps its imprints could not follow.
    pub(super) fn imprint_problems(&self) -> Vec<Problem> {
        self.problems.of_source(&ProblemSource::Imprints)
    }

    /// Returns the live entity `id` names, if any.
    pub(super) fn live(&self, id: PersistentId) -> Option<EntityId> {
        self.world.entity_with_id(id)
    }

    /// Returns the name of the entity `id` names, if it lives.
    pub(super) fn name(&self, id: PersistentId) -> Option<String> {
        let entity = self.live(id)?;
        (self.world.get::<Name>(entity)).map(|name| name.as_str().to_owned())
    }

    /// Returns where the entity `id` names stands under its parent.
    pub(super) fn translation(&self, id: PersistentId) -> Vec3 {
        self.transform(id).translation
    }

    fn transform(&self, id: PersistentId) -> &Transform {
        (self.world.get::<Transform>(entity(&self.world, id))).expect("placed")
    }

    /// Places the entity `id` names at `translation` under its parent.
    pub(super) fn place(&mut self, id: PersistentId, translation: Vec3) {
        let entity = entity(&self.world, id);
        (self.world.get_mut::<Transform>(entity))
            .expect("placed")
            .translation = translation;
    }
}

/// Returns `file` as a load reads it.
pub(super) fn bytes(file: &SceneFile) -> SceneSource {
    SceneSource::Bytes(Arc::from(file.to_bytes()))
}
