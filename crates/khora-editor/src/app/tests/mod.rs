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

//! The editor application's own state, kept across frames.

mod app_frames;
mod presses_over_the_viewport;
mod project_opens_behind_the_film;
mod saves_as_a_scene_lands;
mod saves_while_playing;
mod stamps_as_the_project_changes;
mod stop_ends_with_its_frame;
mod trust_gates_the_project_open;
mod trust_view;

/// The inspector's view of the inspected entity against its imprint's
/// stamp, kept across frames: it follows what the world says the entity
/// belongs to.
mod stamp_view {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use khora_sdk::editor_ui::{EditorRequest, EditorState, InspectedEntity, InspectedImprint};
    use khora_sdk::khora_data::ecs::{Imprint, World};
    use khora_sdk::khora_data::scene::{
        apply, capture_subtree, detach_imprint, read_scene_file, write_scene_file, CompactEncoding,
        Identity,
    };
    use khora_sdk::prelude::ecs::*;
    use khora_sdk::prelude::math::Vec3;
    use khora_sdk::{GameWorld, MetricsRegistry, SceneFile};

    use super::super::{attach_stamp_view, StampView};
    use crate::commands::{spawn_queued_stamps, spawn_stamp};
    use crate::project_vfs::ProjectVfs;
    use crate::tests::followed_stamps;

    /// A project on disk holding a turret stamp — a root and a barrel —
    /// removed when the test ends.
    struct Project {
        root: PathBuf,
        vfs: Arc<Mutex<ProjectVfs>>,
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn project(name: &str) -> Project {
        let mut world = World::new();
        let root = world.spawn((Transform::identity(), Name::new("Turret")));
        let barrel = world.spawn((
            Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            Name::new("Barrel"),
        ));
        world.set_parent(barrel, Some(root));
        world.mark_authored(root).expect("authored");
        world.mark_authored(barrel).expect("authored");
        let record = capture_subtree(&world, root).expect("the turret captures");

        let dir = std::env::temp_dir().join(format!("khora-editor-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("an old project is removed");
        }
        let stamps = dir.join("assets").join("stamps");
        std::fs::create_dir_all(&stamps).expect("the stamp folder");
        let file = write_scene_file(&record, &CompactEncoding).expect("the stamp writes");
        std::fs::write(stamps.join("turret.kstamp"), file.to_bytes())
            .expect("the stamp is written");
        let vfs = ProjectVfs::open(dir.clone(), Arc::new(MetricsRegistry::new()))
            .expect("the project opens");
        Project {
            root: dir,
            vfs: Arc::new(Mutex::new(vfs)),
        }
    }

    /// Whether a frame's inspection of `entity` shows it against a stamp.
    fn inspect(
        view: &mut Option<StampView>,
        project: &Project,
        world: &GameWorld,
        entity: EntityId,
    ) -> bool {
        inspected(view, project, world, entity).is_some()
    }

    /// The expansion of the stamp `view` holds.
    fn expansion(view: &mut Option<StampView>) -> &mut World {
        let found = view.as_mut().and_then(|view| view.found.as_mut());
        &mut found.expect("a view of an imprint").1
    }

    /// A frame's inspection of `entity`: the view attached to a fresh
    /// inspected entity, as `extract_inspected` leaves it each frame.
    fn inspected(
        view: &mut Option<StampView>,
        project: &Project,
        world: &GameWorld,
        entity: EntityId,
    ) -> Option<InspectedImprint> {
        let mut state = EditorState {
            inspected: Some(InspectedEntity {
                entity,
                name: String::new(),
                components_json: Vec::new(),
                stamp: None,
                declared: Vec::new(),
            }),
            ..EditorState::default()
        };
        attach_stamp_view(view, Some(&project.vfs), world, &mut state);
        state.inspected.and_then(|inspected| inspected.stamp)
    }

    /// The barrel the author moves under an entity of the scene stays a member of
    /// its imprint, and shows its stamp. Detached, the imprint's members show none
    /// on the next frame, though the selection and the project's files did not change.
    #[test]
    fn a_member_shows_its_stamp_wherever_it_hangs_until_its_imprint_is_detached() {
        let project = project("stamp-view-reparent");
        let mut world = GameWorld::new();
        let state = Arc::new(Mutex::new(EditorState::default()));
        let turret = project
            .vfs
            .lock()
            .expect("the project")
            .resolve_uuid("stamps/turret.kstamp");
        state
            .lock()
            .expect("the editor state")
            .push_request(EditorRequest::SpawnStamp {
                stamp: turret,
                parent: None,
            });
        spawn_queued_stamps(Some(&project.vfs), &mut world, &state);
        let root = world
            .iter_entities()
            .find(|e| world.get_component::<Imprint>(*e).is_some())
            .expect("the turret spawns");
        let barrel = world
            .iter_entities()
            .find(|e| {
                world
                    .get_component::<Parent>(*e)
                    .is_some_and(|parent| parent.0 == root)
            })
            .expect("the barrel hangs under the root");
        let mut view = None;
        assert!(inspect(&mut view, &project, &world, barrel), "a member");

        let base = world.spawn((Transform::identity(), Name::new("Base")));
        world.set_parent(barrel, Some(base));

        assert!(
            inspect(&mut None, &project, &world, barrel),
            "a view built afresh"
        );
        assert!(
            inspect(&mut view, &project, &world, barrel),
            "hung elsewhere, the barrel is not seen as a member"
        );

        assert!(detach_imprint(world.inner_world_mut(), root));
        assert!(
            !inspect(&mut view, &project, &world, barrel),
            "detached, the barrel is still seen as a member"
        );
    }

    /// An edit that leaves the hierarchy and the project's files as they
    /// were keeps the stamp's expansion: the stamp is not read again.
    #[test]
    fn a_component_edit_keeps_the_stamp_view() {
        let project = project("stamp-view-kept");
        let mut world = GameWorld::new();
        let state = Arc::new(Mutex::new(EditorState::default()));
        let turret = project
            .vfs
            .lock()
            .expect("the project")
            .resolve_uuid("stamps/turret.kstamp");
        state
            .lock()
            .expect("the editor state")
            .push_request(EditorRequest::SpawnStamp {
                stamp: turret,
                parent: None,
            });
        spawn_queued_stamps(Some(&project.vfs), &mut world, &state);
        let root = world
            .iter_entities()
            .find(|e| world.get_component::<Imprint>(*e).is_some())
            .expect("the turret spawns");
        let mut view = None;
        assert!(inspect(&mut view, &project, &world, root), "the root");

        world
            .get_component_mut::<Transform>(root)
            .expect("placed")
            .scale = Vec3::new(2.0, 2.0, 2.0);
        let known = expansion(&mut view).spawn(Name::new("Known"));

        assert!(inspect(&mut view, &project, &world, root), "the root");
        assert!(
            expansion(&mut view).contains(known),
            "the stamp was read again for an edit that changed nothing it depends on"
        );
    }

    /// **An imprint that followed its stamp is shown against the stamp followed**:
    /// a value the file changed under it reads as no override of its own.
    #[test]
    fn a_followed_stamp_is_the_one_its_imprint_is_shown_against() {
        let project = project("stamp-view-followed");
        let runtime = followed_stamps::runtime_over(&project.vfs);
        let mut world = GameWorld::new();
        let turret =
            (project.vfs.lock().expect("the project")).resolve_uuid("stamps/turret.kstamp");
        spawn_stamp(Some(&project.vfs), &mut world, turret, None);
        let root = world
            .iter_entities()
            .find(|e| world.get_component::<Imprint>(*e).is_some())
            .expect("the turret spawns");
        let mut view = None;
        assert!(inspect(&mut view, &project, &world, root), "the root");

        let file = project.root.join("assets/stamps/turret.kstamp");
        let bytes = std::fs::read(&file).expect("the stamp file reads");
        let record = read_scene_file(&SceneFile::from_bytes(&bytes).expect("a scene file"))
            .expect("the stamp reads");
        let mut stamp = World::new();
        apply(&mut stamp, &record, Identity::Keep).expect("the stamp opens");
        let stamp_root = stamp.entity_with_id(record.entities[0]).expect("the root");
        stamp.get_mut::<Name>(stamp_root).expect("named").0 = "Turret Mk2".into();
        let edited = capture_subtree(&stamp, stamp_root).expect("the turret captures");
        let edited = write_scene_file(&edited, &CompactEncoding).expect("the stamp writes");
        std::fs::write(&file, edited.to_bytes()).expect("the stamp is written");
        followed_stamps::hear_writes(&project.vfs);
        followed_stamps::settle(&runtime, &mut world);

        let name = world.get_component::<Name>(root).map(Name::as_str);
        assert_eq!(name, Some("Turret Mk2"), "the imprint follows");
        let shown = inspected(&mut view, &project, &world, root).expect("still an imprint");
        assert_eq!(shown.override_count(), 0, "{:?}", shown.components);
    }
}
