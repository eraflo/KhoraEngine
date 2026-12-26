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

//! The stamp commands against a project on disk: spawning a stamp from
//! its file, and saving part of the scene as a stamp.

use std::collections::HashMap;
use std::path::PathBuf;

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_core::ecs::PersistentId;
use khora_sdk::khora_core::renderer::api::gpu_scene::Mesh;
use khora_sdk::khora_data::ecs::{Imprint, World};
use khora_sdk::khora_data::scene::{
    capture_subtree, lay_stamp, read_scene_file, write_scene_file, CompactEncoding, SceneRecord,
    StampSource,
};
use khora_sdk::{MetricsRegistry, SceneFile};

use super::super::*;

const TURRET: &str = "stamps/turret.kstamp";
const TOWER: &str = "stamps/tower.kstamp";

/// Stamps held in memory, by asset id.
struct Library(HashMap<AssetUUID, SceneRecord>);

impl StampSource for Library {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.0
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("no stamp {id:?} in the library"))
    }
}

/// A turret stamp — a root and its barrel — and the barrel's id in it.
fn turret_stamp() -> (SceneRecord, PersistentId) {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new("Turret")));
    let barrel = world.spawn((Transform::identity(), Name::new("Barrel")));
    world.set_parent(barrel, Some(root));
    world.mark_authored(root).expect("authored");
    let barrel = world.mark_authored(barrel).expect("authored");
    (
        capture_subtree(&world, root).expect("the turret captures"),
        barrel,
    )
}

/// A project on disk holding the turret stamp as `TURRET`, removed when the
/// test ends.
struct Project {
    root: PathBuf,
    vfs: Arc<Mutex<ProjectVfs>>,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn project(name: &str, turret: &SceneRecord) -> Project {
    let root = std::env::temp_dir().join(format!("khora-editor-{name}-{}", std::process::id()));
    if root.exists() {
        std::fs::remove_dir_all(&root).expect("an old project is removed");
    }
    let stamps = root.join("assets").join("stamps");
    std::fs::create_dir_all(&stamps).expect("the stamp folder");
    let file = write_scene_file(turret, &CompactEncoding).expect("the stamp writes");
    std::fs::write(stamps.join("turret.kstamp"), file.to_bytes()).expect("the stamp is written");
    let vfs = ProjectVfs::open(root.clone(), Arc::new(MetricsRegistry::new()))
        .expect("the project opens");
    Project {
        root,
        vfs: Arc::new(Mutex::new(vfs)),
    }
}

impl Project {
    fn uuid(&self, rel: &str) -> AssetUUID {
        self.vfs.lock().expect("the project").resolve_uuid(rel)
    }
}

/// The entities of `world` that are an imprint's root, with the
/// stamp each links to.
fn imprint_roots(world: &GameWorld) -> Vec<(EntityId, AssetUUID)> {
    world
        .iter_entities()
        .filter_map(|e| {
            world
                .get_component::<Imprint>(e)
                .map(|link| (e, link.stamp))
        })
        .collect()
}

/// Spawning a stamp from the project makes a linked imprint: one root
/// carrying the link to the stamp's file, its barrel under the id derived
/// from that root — so an edit of the file reaches it on the next load.
#[test]
fn spawning_a_stamp_links_the_imprint() {
    let (turret, barrel) = turret_stamp();
    let project = project("stamp-spawn", &turret);
    let mut world = GameWorld::new();
    let state = Arc::new(Mutex::new(EditorState::default()));
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SpawnStamp {
            stamp: project.uuid(TURRET),
            parent: None,
        });

    spawn_queued_stamps(Some(&project.vfs), &mut world, &state);

    let roots = imprint_roots(&world);
    assert_eq!(roots.len(), 1, "one imprint root: {roots:?}");
    let (root, stamp) = roots[0];
    assert_eq!(stamp, project.uuid(TURRET));
    let imprint = world
        .inner_world()
        .persistent_id(root)
        .expect("the root has an id");
    let barrel = world
        .inner_world()
        .entity_with_id(PersistentId::within(imprint, barrel))
        .expect("the barrel is known by the id derived from the root");
    assert_eq!(
        world.get_component::<Parent>(barrel).map(|p| p.0),
        Some(root)
    );
    assert_eq!(world.iter_entities().count(), 2);
}

/// Saving a subtree that holds an imprint as a stamp writes the imprint
/// as a link to its stamp — no row of its members — and spawning that new
/// stamp brings the nested imprint back linked.
#[test]
fn saving_a_subtree_as_a_stamp_keeps_its_imprints_linked() {
    let (turret, barrel) = turret_stamp();
    let project = project("stamp-save", &turret);
    let turret_id = project.uuid(TURRET);
    let library = Library(HashMap::from([(turret_id, turret)]));
    let mut world = GameWorld::new();
    let tower = world.spawn((Transform::identity(), Name::new("Tower")));
    world
        .inner_world_mut()
        .mark_authored(tower)
        .expect("authored");
    let nested =
        lay_stamp(world.inner_world_mut(), turret_id, &library).expect("the turret instantiates");
    world.set_parent(nested, Some(tower));
    let nested = world
        .inner_world()
        .persistent_id(nested)
        .expect("the turret has an id");
    let state = Arc::new(Mutex::new(EditorState::default()));
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SaveAsStampAt {
            entity: tower,
            path: TOWER.to_owned(),
        });

    save_queued_stamps(Some(&project.vfs), &world, &state);

    let bytes = std::fs::read(
        project
            .root
            .join("assets")
            .join("stamps")
            .join("tower.kstamp"),
    )
    .expect("the tower stamp is written");
    let record = read_scene_file(&SceneFile::from_bytes(&bytes).expect("a scene file"))
        .expect("the tower stamp reads");
    assert_eq!(record.imprints.len(), 1, "the turret is kept as a link");
    assert_eq!(record.imprints[0].stamp, turret_id);
    assert_eq!(record.imprints[0].root, nested);
    assert!(
        !record
            .pages
            .iter()
            .any(|page| page.rows.contains(&PersistentId::within(nested, barrel))),
        "the tower stamp holds a row of the turret's barrel"
    );

    let mut spawned = GameWorld::new();
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SpawnStamp {
            stamp: project.uuid(TOWER),
            parent: None,
        });
    spawn_queued_stamps(Some(&project.vfs), &mut spawned, &state);
    let mut links: Vec<AssetUUID> = imprint_roots(&spawned)
        .into_iter()
        .map(|(_, stamp)| stamp)
        .collect();
    links.sort();
    let mut expected = vec![project.uuid(TOWER), turret_id];
    expected.sort();
    assert_eq!(
        links, expected,
        "the tower and its nested turret are both linked"
    );
}

/// Saving an imprint of a stamp over that stamp's own file — dropping a
/// spawned turret back where `turret.kstamp` lives — must not leave a
/// stamp that links to itself: the file still holds a turret, and spawning
/// it still brings the root and its barrel.
#[test]
fn saving_an_imprint_over_its_own_stamp_keeps_the_stamp_whole() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-overwrite", &turret);
    let mut world = GameWorld::new();
    let state = Arc::new(Mutex::new(EditorState::default()));
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SpawnStamp {
            stamp: project.uuid(TURRET),
            parent: None,
        });
    spawn_queued_stamps(Some(&project.vfs), &mut world, &state);
    let (root, _) = imprint_roots(&world)[0];

    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SaveAsStampAt {
            entity: root,
            path: TURRET.to_owned(),
        });
    save_queued_stamps(Some(&project.vfs), &world, &state);

    let mut spawned = GameWorld::new();
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SpawnStamp {
            stamp: project.uuid(TURRET),
            parent: None,
        });
    spawn_queued_stamps(Some(&project.vfs), &mut spawned, &state);
    assert_eq!(
        spawned.iter_entities().count(),
        2,
        "the turret stamp no longer spawns its root and barrel"
    );
}

/// Dropping a spawned `Turret` imprint into the folder its stamp lives in
/// names the file after the entity — `Turret.kstamp` — which, where file
/// names ignore case, is the very `turret.kstamp` it came from. The stamp
/// written over it must still hold a turret: spawning it still brings the
/// root and its barrel.
#[test]
fn saving_an_imprint_over_its_stamp_under_another_case_keeps_the_stamp_whole() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-overwrite-case", &turret);
    let mut world = GameWorld::new();
    let state = Arc::new(Mutex::new(EditorState::default()));
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SpawnStamp {
            stamp: project.uuid(TURRET),
            parent: None,
        });
    spawn_queued_stamps(Some(&project.vfs), &mut world, &state);
    let (root, _) = imprint_roots(&world)[0];

    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SaveAsStampAt {
            entity: root,
            path: "stamps/Turret.kstamp".to_owned(),
        });
    save_queued_stamps(Some(&project.vfs), &world, &state);

    let mut spawned = GameWorld::new();
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SpawnStamp {
            stamp: project.uuid(TURRET),
            parent: None,
        });
    spawn_queued_stamps(Some(&project.vfs), &mut spawned, &state);
    assert_eq!(
        spawned.iter_entities().count(),
        2,
        "the turret stamp no longer spawns its root and barrel"
    );
}

/// **A stamp saved with a mesh made in code reports what it left out**, as a
/// save problem on the entity holding it: the file holds no such mesh.
#[test]
fn saving_a_stamp_holding_a_mesh_made_in_code_reports_it_as_a_save_problem() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-save-problems", &turret);
    let mut world = GameWorld::new();
    let made = world.spawn((
        Transform::identity(),
        Name::new("Made"),
        khora_sdk::khora_data::ecs::AssetRef::<Mesh>::Made(AssetUUID::new()),
    ));
    world
        .inner_world_mut()
        .mark_authored(made)
        .expect("authored");
    let state = Arc::new(Mutex::new(EditorState::default()));
    state
        .lock()
        .expect("the editor state")
        .push_request(EditorRequest::SaveAsStampAt {
            entity: made,
            path: "stamps/made.kstamp".to_owned(),
        });

    save_queued_stamps(Some(&project.vfs), &world, &state);

    let problems = super::take_save_problems(&state).expect("the save reports its problems");
    assert!(
        problems.iter().any(|problem| problem.entity == Some(made)
            && problem.component.as_deref() == Some("AssetRef<Mesh>")),
        "the stamp save does not report the mesh made in code: {problems:#?}"
    );
}

/// **A stamp saved as at a path the project refuses writes nothing and leaves nothing to report.**
#[test]
fn a_stamp_saved_as_a_refused_path_writes_nothing_and_reports_nothing() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-save-as-refused", &turret);
    let mut world = GameWorld::new();
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    world
        .inner_world_mut()
        .mark_authored(root)
        .expect("authored");
    let stamps = project.root.join("assets").join("stamps");

    let left_out = super::super::stamp::save_stamp_as(
        Some(&project.vfs),
        &world,
        root,
        &stamps.join("crate.kstamp."),
    );

    assert!(left_out.is_none(), "a refused path is said saved");
    assert_eq!(
        std::fs::read_dir(&stamps).expect("the stamps").count(),
        1,
        "something was written beside the turret"
    );
}

/// **A stamp saved as at a path that cannot be written lands nothing.**
#[test]
fn a_stamp_saved_as_a_path_that_cannot_be_written_lands_nothing() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-save-as-failed", &turret);
    let mut world = GameWorld::new();
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    world
        .inner_world_mut()
        .mark_authored(root)
        .expect("authored");
    let blocker = project.root.join("blocker");
    std::fs::write(&blocker, b"a file, not a folder").expect("the blocker is written");

    let left_out = super::super::stamp::save_stamp_as(
        Some(&project.vfs),
        &world,
        root,
        &blocker.join("crate.kstamp"),
    );

    assert!(left_out.is_none(), "a failed write is said saved");
}

/// **A stamp saved as outside the project's assets writes nothing**: a stamp is saved in its project, as a scene is.
#[test]
fn a_stamp_saved_as_outside_the_projects_assets_writes_nothing() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-save-as-outside", &turret);
    let mut world = GameWorld::new();
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    world
        .inner_world_mut()
        .mark_authored(root)
        .expect("authored");
    let outside = project.root.join("crate.kstamp");

    let left_out = super::super::stamp::save_stamp_as(Some(&project.vfs), &world, root, &outside);

    assert!(
        left_out.is_none(),
        "a stamp outside the project is said saved"
    );
    assert!(!outside.exists(), "a stamp was written outside the project");
}

/// **A stamp saved as is a file the project reads as a stamp**: a name with no `.kstamp` is never written as a stamp, where nothing would list or spawn it.
#[test]
fn a_stamp_saved_as_a_file_not_named_kstamp_is_not_written_there() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-save-as-no-extension", &turret);
    let mut world = GameWorld::new();
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    world
        .inner_world_mut()
        .mark_authored(root)
        .expect("authored");
    let picked = project.root.join("assets").join("stamps").join("crate");

    super::super::stamp::save_stamp_as(Some(&project.vfs), &world, root, &picked);

    assert!(
        !picked.exists(),
        "a stamp was written in a file the project does not read as one"
    );
}

/// **A stamp saved as with no project open writes nothing.**
#[test]
fn a_stamp_saved_as_with_no_project_open_writes_nothing() {
    let (turret, _) = turret_stamp();
    let project = project("stamp-save-as-no-project", &turret);
    let mut world = GameWorld::new();
    let root = world.spawn((Transform::identity(), Name::new("Crate")));
    world
        .inner_world_mut()
        .mark_authored(root)
        .expect("authored");
    let picked = project
        .root
        .join("assets")
        .join("stamps")
        .join("crate.kstamp");

    let left_out = super::super::stamp::save_stamp_as(None, &world, root, &picked);

    assert!(
        left_out.is_none(),
        "a stamp is said saved with no project open"
    );
    assert!(!picked.exists(), "a stamp was written with no project open");
}
