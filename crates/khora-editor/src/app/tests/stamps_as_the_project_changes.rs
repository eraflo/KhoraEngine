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

//! The stamps the scene's imprints stand on as the project changes around them:
//! another project opened, files written, removed or exported again from outside.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::EditorState;
use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_core::problems::{Problem, ProblemSource, Problems};
use khora_sdk::khora_data::ecs::{Imprint, World};
use khora_sdk::khora_data::scene::{
    capture_subtree, collapse, lay_stamp, write_scene_file, CompactEncoding, SceneRecord,
    StampCatalog, StampLibrary, StampRevisions,
};
use khora_sdk::khora_data::AssetStore;
use khora_sdk::prelude::ecs::*;
use khora_sdk::{AssetWatch, GameWorld, MetricsRegistry, ReadinessHold, DEFAULT_SCENE_REL_PATH};

use crate::app::project_open::{land_opened_project, start_opening_project, OpeningProject};
use crate::commands::spawn_stamp;
use crate::play_stamps::PlayStamps;
use crate::project_stamps::ProjectStamps;
use crate::project_vfs::ProjectVfs;
use crate::scene_io;
use crate::tests::followed_stamps;
use crate::tests::gltf_fixture::{GltfProject, SHIP_GLTF};
use crate::tests::project_index::IndexingEngine;
use crate::tests::scene_loads;

/// The stamp every project of these tests holds, under one id.
const CRATE: &str = "stamps/crate.kstamp";

/// A project on disk whose default scene holds one crate, removed when dropped.
struct Project(PathBuf);

impl Project {
    /// A project whose crate stamp's root is called `named`.
    fn with_a_crate(test: &str, named: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("khora-editor-stamps-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Self(root);
        project.write(CRATE, &stamp_bytes(&one_entity(named)));
        let vfs = ProjectVfs::open(project.0.clone(), Arc::new(MetricsRegistry::new()))
            .expect("the project opens");
        let vfs = Arc::new(Mutex::new(vfs));
        let mut world = GameWorld::new();
        spawn_stamp(Some(&vfs), &mut world, AssetUUID::new_v5(CRATE), None);
        assert_eq!(imprint_names(&world), [named], "the crate is laid");
        let saved = scene_io::save_scene_in_project(
            &mut vfs.lock().expect("the project"),
            &world,
            Path::new(DEFAULT_SCENE_REL_PATH),
        );
        assert!(saved, "the scene saves");
        project
    }

    /// The path of the asset at `rel`.
    fn path(&self, rel: &str) -> PathBuf {
        self.0.join("assets").join(rel)
    }

    /// Writes `bytes` as the asset at `rel`.
    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.path(rel);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, bytes).expect("the asset is written");
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A stamp of one entity called `name`.
fn one_entity(name: &str) -> SceneRecord {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new(name)));
    world.mark_authored(root).expect("authored");
    capture_subtree(&world, root).expect("the stamp captures")
}

fn stamp_bytes(record: &SceneRecord) -> Vec<u8> {
    write_scene_file(record, &CompactEncoding)
        .expect("the stamp writes")
        .to_bytes()
}

/// The names the roots of the imprints of `world` bear, sorted.
fn imprint_names(world: &GameWorld) -> Vec<String> {
    let mut names: Vec<String> = world
        .iter_entities()
        .filter(|entity| world.get_component::<Imprint>(*entity).is_some())
        .filter_map(|entity| world.get_component::<Name>(entity))
        .map(|name| name.as_str().to_owned())
        .collect();
    names.sort();
    names
}

/// The editor over the engine's asset service, index and scene loads, its frames played by hand.
struct Editor {
    engine: IndexingEngine,
    watch: Arc<AssetWatch>,
    state: Arc<Mutex<EditorState>>,
    world: GameWorld,
    hold: Option<ReadinessHold>,
    play: Arc<PlayStamps>,
    vfs: Option<Arc<Mutex<ProjectVfs>>>,
}

impl Editor {
    fn new() -> Self {
        let mut engine = IndexingEngine::new();
        let runtime = &mut engine.runtime;
        scene_loads::install(runtime);
        khora_sdk::scripts::install(runtime);
        runtime.resources.insert(AssetStore::new());
        let play = Arc::new(PlayStamps::default());
        runtime
            .resources
            .insert(StampLibrary(Arc::clone(&play) as _));
        let watch = (runtime.resources.get::<Arc<AssetWatch>>())
            .cloned()
            .expect("`scripts::install` installs the watch");
        let world = scene_loads::engine_world(runtime);
        Self {
            engine,
            watch,
            state: Arc::default(),
            world,
            hold: None,
            play,
            vfs: None,
        }
    }

    /// Opens `project` in place of the one open: its scene is filed, and has not landed.
    fn open(&mut self, project: &Project) {
        let mut opening: Option<OpeningProject> = start_opening_project(
            project.0.clone(),
            Some(khora_sdk::trust::ProjectTrust::Trusted),
            &self.engine.runtime,
            &self.state,
            &mut self.hold,
        );
        self.engine.frame();
        let landed = land_opened_project(
            &mut opening,
            &mut self.world,
            &self.engine.runtime,
            &self.engine.shared,
            &self.watch,
            &self.state,
            &mut self.hold,
        );
        self.vfs = Some(landed.expect("the project lands"));
        let revisions = (self.engine.runtime.resources)
            .get::<Arc<StampRevisions>>()
            .expect("the scene loads hold the revisions");
        self.play
            .follow(self.vfs.as_ref(), &StampCatalog::new(), revisions);
    }

    /// Hears that the file at `rel` was made, changed or removed, as the editor's watch
    /// does: what was read of it is dropped, and a reindex is filed.
    fn hear(&self, rel: &str) {
        let mut vfs = self.project().lock().expect("the project");
        vfs.assets()
            .invalidate_through(rel, &|path| vfs.resolve_uuid(path));
        vfs.reindex().expect("the reindex is filed");
    }

    /// Lands the reindex built.
    fn land_index(&self) {
        self.engine.intake();
        let landed = self.project().lock().expect("the project").land();
        assert!(landed.is_some_and(|landed| landed.outcome.is_ok()));
    }

    /// Plays frames until the scene loads landed and the imprints followed.
    fn settle(&mut self) {
        followed_stamps::settle(&self.engine.runtime, &mut self.world);
    }

    fn project(&self) -> &Arc<Mutex<ProjectVfs>> {
        self.vfs.as_ref().expect("a project is open")
    }

    /// What the Problems list says of the imprints.
    fn imprint_problems(&self) -> Vec<Problem> {
        (self.engine.runtime.resources.get::<Arc<Problems>>())
            .expect("the runtime holds the Problems")
            .of_source(&ProblemSource::Imprints)
    }
}

/// **The stamps a project could not follow leave the Problems with it**: the next
/// project's imprints stand on stamps that read.
#[test]
fn the_problems_of_a_projects_imprints_leave_with_it() {
    let former = Project::with_a_crate("problems-former", "Crate");
    let next = Project::with_a_crate("problems-next", "Barrel");
    let mut editor = Editor::new();
    editor.open(&former);
    editor.settle();
    former.write(CRATE, b"not a stamp");
    editor.hear(CRATE);
    editor.settle();
    assert_eq!(editor.imprint_problems().len(), 1, "the premise: broken");

    editor.open(&next);
    editor.settle();

    assert_eq!(imprint_names(&editor.world), ["Barrel"]);
    assert_eq!(editor.imprint_problems(), []);
}

/// **A scene of the former project, withdrawn before it was prepared, leaves none of
/// its stamps to the next one**: both projects give one id to two stamps.
#[test]
fn a_withdrawn_scene_leaves_no_stamp_to_the_next_project() {
    let former = Project::with_a_crate("withdrawn-former", "Former crate");
    let next = Project::with_a_crate("withdrawn-next", "Next crate");
    let mut editor = Editor::new();
    editor.open(&former);

    editor.open(&next);
    editor.settle();

    assert_eq!(imprint_names(&editor.world), ["Next crate"]);
}

/// **A stamp edited to hold a stamp made with it is followed once both are indexed**,
/// even when the follow was read before the reindex landed.
#[test]
fn a_stamp_holding_a_new_one_is_followed_once_the_reindex_lands() {
    const LID: &str = "stamps/lid.kstamp";
    let project = Project::with_a_crate("holds-a-new-stamp", "Crate");
    let mut editor = Editor::new();
    editor.open(&project);
    editor.settle();
    assert_eq!(imprint_names(&editor.world), ["Crate"]);

    // Both files come from outside the editor, as a pull brings them.
    project.write(LID, &stamp_bytes(&one_entity("Lid")));
    let outside = ProjectVfs::open(project.0.clone(), Arc::new(MetricsRegistry::new()))
        .expect("the project opens elsewhere");
    let outside = Mutex::new(outside);
    let stamps = ProjectStamps(&outside);
    let mut world = World::new();
    let root = lay_stamp(&mut world, AssetUUID::new_v5(CRATE), &stamps).expect("the crate");
    khora_sdk::khora_data::scene::detach_imprint(&mut world, root);
    let lid = lay_stamp(&mut world, AssetUUID::new_v5(LID), &stamps).expect("the lid");
    world.set_parent(lid, Some(root));
    let record = capture_subtree(&world, root).expect("the crate captures");
    let record = collapse(&record, &stamps).expect("the crate links to its lid");
    assert_eq!(record.imprints.len(), 1, "the premise: the lid is a link");
    project.write(CRATE, &stamp_bytes(&record));

    // One run of the background takes the reindex and the follow.
    editor.hear(CRATE);
    editor.hear(LID);
    editor.engine.build();
    editor.settle();
    editor.land_index();
    editor.engine.build();
    editor.land_index();
    editor.settle();

    assert_eq!(editor.imprint_problems(), []);
    assert_eq!(imprint_names(&editor.world), ["Crate", "Lid"]);
}

/// **A stamp whose file was removed is named by its file**: its id says nothing to
/// who has to bring the file back.
#[test]
fn a_removed_stamp_is_named_by_its_file() {
    let project = Project::with_a_crate("removed-stamp", "Crate");
    let mut editor = Editor::new();
    editor.open(&project);
    editor.settle();

    std::fs::remove_file(project.path(CRATE)).expect("the stamp is removed");
    editor.hear(CRATE);
    editor.engine.build();
    editor.land_index();
    editor.settle();

    assert_eq!(imprint_names(&editor.world), ["Crate"], "the imprint stays");
    let problems = editor.imprint_problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].module.as_deref(), Some(CRATE), "{problems:?}");
}

/// **A glTF exported again reaches the imprints of its scene**: the file changes, and
/// the scene is a part of it, with an id of its own.
#[test]
fn a_gltf_exported_again_reaches_the_imprints_of_its_scene() {
    const SHIP: &str = "models/ship.gltf";
    let project = GltfProject::with("exported-again", &[(SHIP, SHIP_GLTF)]);
    let runtime = followed_stamps::runtime_over(&project.vfs);
    let mut world = GameWorld::new();
    spawn_stamp(
        Some(&project.vfs),
        &mut world,
        project.sub(SHIP, "scene"),
        None,
    );
    let hull = world
        .iter_entities()
        .find(|entity| {
            (world.get_component::<Name>(*entity)).is_some_and(|name| name.as_str() == "Hull")
        })
        .expect("the ship is laid");

    let moved = SHIP_GLTF.replace("[3.0, 0.0, 0.0]", "[7.0, 0.0, 0.0]");
    std::fs::write(project.path(SHIP), moved).expect("the file is exported again");
    {
        let mut vfs = project.vfs.lock().expect("the project");
        vfs.assets()
            .invalidate_through(SHIP, &|path| vfs.resolve_uuid(path));
        vfs.reindex().expect("the project reindexes");
    }
    followed_stamps::settle(&runtime, &mut world);

    let at = world.get_component::<Transform>(hull).expect("placed");
    assert_eq!(at.translation.x, 7.0, "the hull stands where it was");
}
