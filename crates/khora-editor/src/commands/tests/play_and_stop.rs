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
//! **Play and Stop**: Stop gives back the world Play found, entity for entity, at the
//! boundary of the frame it is pressed on, whatever the play or the game did meanwhile.

use khora_sdk::editor_ui::{EditorRequest, Transport};
use khora_sdk::khora_core::asset::ProceduralMesh;
use khora_sdk::khora_core::ecs::PersistentId;
use khora_sdk::khora_core::renderer::api::gpu_scene::{create_cube, Mesh};
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::khora_data::scene::loading::{LoadKind, LoadTicket, SceneSource};
use khora_sdk::khora_data::scene::NoStamps;
use khora_sdk::prelude::math::Vec3;
use khora_sdk::{SerializationGoal, SerializationService};

use super::*;
use crate::tests::editor_frames::{
    ask, assert_nothing_laid, end_a_stop, is_restoring, names, play_mode, EditorFrames,
};
use crate::tests::followed_stamps;
use crate::tests::scene_files::write_scene;

/// What Stop gives back of an entity.
#[derive(Debug, PartialEq)]
pub(super) struct Found {
    entity: EntityId,
    id: Option<PersistentId>,
    name: Option<Name>,
    transform: Option<Transform>,
    parent: Option<EntityId>,
    children: Option<Children>,
    lit: bool,
    mesh: Option<AssetRef<Mesh>>,
}

/// Returns every entity of `world` as Stop must give it back, sorted by slot.
pub(super) fn found(world: &GameWorld) -> Vec<Found> {
    let mut found: Vec<_> = world
        .iter_entities()
        .map(|entity| Found {
            entity,
            id: world.inner_world().persistent_id(entity),
            name: world.get_component::<Name>(entity).cloned(),
            transform: world.get_component::<Transform>(entity).copied(),
            parent: world.get_component::<Parent>(entity).map(|parent| parent.0),
            children: world.get_component::<Children>(entity).cloned(),
            lit: world.get_component::<Light>(entity).is_some(),
            mesh: world.get_component::<AssetRef<Mesh>>(entity).cloned(),
        })
        .collect();
    found.sort_by_key(|found| found.entity.index);
    found
}

/// Spawns an entity called `name` in `world`, as the editor does.
pub(super) fn author(world: &mut GameWorld, name: &str) -> EntityId {
    let entity = world.spawn((Transform::identity(), Name::new(name)));
    (world.inner_world_mut().mark_authored(entity)).expect("authored");
    entity
}

/// Returns an editor editing "Root" alone, over `engine`.
pub(super) fn editing(engine: &EditorFrames) -> (GameWorld, Arc<Mutex<EditorState>>, EntityId) {
    start_editing(&engine.runtime);
    let mut world = engine.world();
    let root = author(&mut world, "Root");
    (world, Arc::new(Mutex::new(EditorState::default())), root)
}

/// Files a scene holding "Hero" alone, added to `world`, as a game does.
fn file_hero(engine: &EditorFrames, world: &mut GameWorld) -> LoadTicket {
    let mut hero = GameWorld::new();
    author(&mut hero, "Hero");
    let file = SerializationService::new()
        .save_world(hero.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    let source = SceneSource::Bytes(Arc::from(file.to_bytes()));
    (engine.hub()).file(
        world.inner_world_mut(),
        LoadKind::Add(source),
        Arc::new(NoStamps),
    )
}

fn move_to(world: &mut GameWorld, entity: EntityId, at: Vec3) {
    let mut transform = world
        .get_component_mut::<Transform>(entity)
        .expect("placed");
    transform.translation = at;
}

/// **Stop gives back what Play found**, saved or not: every entity under its own
/// `EntityId`, its values, the hierarchy, a mesh made in code. What the editor names of
/// it stays named, and what it names of the play goes with the play.
#[test]
fn stop_gives_back_what_play_found() {
    let file = std::env::temp_dir().join(format!(
        "khora-editor-stop-gives-back-{}.kscene",
        std::process::id()
    ));
    let mut saved = GameWorld::new();
    author(&mut saved, "Root");
    write_scene(&saved, &file);
    let engine = EditorFrames::new();
    start_editing(&engine.runtime);
    let mut world = engine.world();
    let state = Arc::new(Mutex::new(EditorState::default()));
    engine.open(&mut world, &state, &file);
    let _ = std::fs::remove_file(&file);
    // Edits no file holds.
    let root = world.iter_entities().next().expect("the scene opened");
    move_to(&mut world, root, Vec3::new(1.0, 2.0, 3.0));
    let lamp = author(&mut world, "Lamp");
    world.add_component(lamp, Light::directional());
    let made = world.add_asset(create_cube(1.0)).expect("a kind known");
    assert!(made.is_made(), "the premise: only the session holds it");
    world.add_component(lamp, made);
    world.set_parent(lamp, Some(root));
    let crate_ = author(&mut world, "Crate");
    let sphere = ProceduralMesh::new(
        khora_sdk::khora_core::asset::ProceduralMeshKind::Sphere,
        [0.5, 16.0, 16.0, 0.0],
    );
    world.add_component(crate_, AssetRef::<Mesh>::Local(sphere));
    let before = found(&world);
    (state.lock().expect("the editor state").selection).extend([crate_, lamp]);

    engine.play(&mut world, &state);
    move_to(&mut world, root, Vec3::new(9.0, 9.0, 9.0));
    world.set_parent(lamp, None);
    world.remove_component::<Light>(lamp);
    world.despawn(crate_);
    let since = world.spawn((Transform::identity(), Name::new("Spawned in play")));
    {
        let mut state = state.lock().expect("the editor state");
        state.selection.insert(since);
        state.hidden_entities.extend([since, lamp]);
        state.renaming_entity = Some(since);
    }
    engine.frame(&mut world, &state);
    assert_ne!(found(&world), before, "the premise: the play changed it");
    engine.press(Transport::Stop, &mut world, &state);

    assert_eq!(found(&world), before);
    let state = state.lock().expect("the editor state");
    assert_eq!(state.play_mode, PlayMode::Editing);
    assert_eq!(state.selection, [crate_, lamp].into());
    assert_eq!(state.hidden_entities, [lamp].into());
    assert_eq!(state.renaming_entity, None);
}

/// **Stop is done at the boundary of its own frame**, from a play running or paused:
/// Editing at once, and between the two the world is still the play's, so Play and edits
/// are refused, never put off. Then nothing of the play is left, no checkpoint either.
#[test]
fn stop_is_done_at_the_boundary_of_its_own_frame() {
    for paused in [false, true] {
        let engine = EditorFrames::new();
        let (mut world, state, root) = editing(&engine);
        let before = found(&world);
        engine.play(&mut world, &state);
        world.spawn((Transform::identity(), Name::new("Spawned in play")));
        if paused {
            engine.press(Transport::Pause, &mut world, &state);
            assert_eq!(play_mode(&state), PlayMode::Paused, "premise");
        }
        let played = found(&world);

        ask(&state, EditorRequest::Transport(Transport::Stop));
        engine.before(&mut world, &state);

        assert_eq!(play_mode(&state), PlayMode::Editing, "Editing at once");
        assert!(is_restoring(&state));
        assert_eq!(found(&world), played, "not back before the boundary");
        assert!(!finish_stop(&world, &state), "ended before its time");
        assert!(is_restoring(&state));

        ask(&state, EditorRequest::Transport(Transport::Play));
        process_transport(&mut world, &state, &engine.runtime);
        assert_eq!(play_mode(&state), PlayMode::Editing, "Play is refused");
        (state.lock().expect("the editor state").selection).insert(root);
        apply_delete(&mut world, &state);
        assert_eq!(found(&world), played, "an edit of the play's world");

        engine.boundary(&mut world);
        assert_eq!(found(&world), before);
        assert!(finish_stop(&world, &state), "the Stop ended just now");
        assert!(!is_restoring(&state));
        assert_nothing_laid(&world);
        assert!(!finish_stop(&world, &state), "it ends once");

        engine.settle(&mut world, &state);
        assert_eq!(play_mode(&state), PlayMode::Editing, "the Play fires late");
        assert_eq!(found(&world), before);
    }
}

/// **Stop waits for a scene load filed before it**, which lands on the play and goes with
/// it: landed after the return, it would be added to the scene given back.
#[test]
fn stop_waits_for_a_load_in_flight() {
    let engine = EditorFrames::new();
    let (mut world, state, root) = editing(&engine);
    let before = found(&world);
    engine.play(&mut world, &state);
    let ticket = file_hero(&engine, &mut world);

    engine.press(Transport::Stop, &mut world, &state);

    assert!(is_restoring(&state), "the load is not prepared yet");
    assert_eq!(play_mode(&state), PlayMode::Editing);
    (state.lock().expect("the editor state").selection).insert(root);
    apply_delete(&mut world, &state);
    assert_eq!(names(&world), ["Root"], "an edit of the play's world");

    engine.frame(&mut world, &state);
    assert!(!is_restoring(&state), "the load landed, the return with it");
    let outcome = engine.hub().take_outcome(ticket).expect("it landed");
    assert!(outcome.is_ok(), "{outcome:?}");
    engine.settle(&mut world, &state);
    assert_eq!(found(&world), before, "the load landed on the scene");
    assert_nothing_laid(&world);
}

/// **A stamp edited while playing is followed after Stop**: the follow under way as Stop
/// is pressed never delays it, and the imprint given back takes the file as it stands.
#[test]
fn a_stamp_edited_in_play_is_followed_by_the_scene_stop_gives_back() {
    use super::stamp_apply::{project, spawn_turrets, transform_mut, translation};

    let mut project = project("stop-over-a-follow");
    let engine = EditorFrames::over(std::mem::take(&mut project.runtime));
    start_editing(&engine.runtime);
    let mut world = engine.world();
    let state = Arc::new(Mutex::new(EditorState::default()));
    let turret = spawn_turrets(&project, &mut world, 1).remove(0);
    let barrel = turret.member(&world, project.ids.barrel);
    let barrel_id = PersistentId::within(turret.id, project.ids.barrel);
    let entities = |world: &GameWorld| {
        let mut entities: Vec<_> = world.iter_entities().collect();
        entities.sort_by_key(|entity| entity.index);
        entities
    };
    let before = entities(&world);
    engine.play(&mut world, &state);
    transform_mut(&mut world, turret.root).translation = Vec3::new(9.0, 0.0, 0.0);
    world.spawn((Transform::identity(), Name::new("Spawned in play")));
    let edited = Vec3::new(5.0, 1.0, 0.0);
    project.edit_turret_file(|stamp| {
        let barrel = stamp.entity_with_id(project.ids.barrel).expect("there");
        let mut transform = stamp.get_mut::<Transform>(barrel).expect("placed");
        transform.translation = edited;
    });
    followed_stamps::hear_writes(&project.vfs);
    // Heard of in one frame, filed and prepared in the next.
    for _ in 0..2 {
        followed_stamps::frame(&engine.runtime, &mut world);
    }
    let old = Vec3::new(0.0, 1.0, 0.0);
    assert_eq!(translation(world.inner_world(), barrel_id), old, "premise");

    ask(&state, EditorRequest::Transport(Transport::Stop));
    engine.before(&mut world, &state);
    followed_stamps::frame(&engine.runtime, &mut world);

    assert!(end_a_stop(&mut world, &state), "a follow delays the Stop");
    assert_eq!(entities(&world), before);
    followed_stamps::settle(&engine.runtime, &mut world);
    assert_eq!(translation(world.inner_world(), barrel_id), edited);
    assert_eq!(translation(world.inner_world(), turret.id), Vec3::ZERO);
    assert_eq!(entities(&world), before, "the same entities, followed");
    assert!(world.get_component::<Name>(barrel).is_some());
}

/// **A level saved in play overrides nothing its stamp changed since Play**: its imprints
/// are compared with the stamp they were laid from, the one of the scene Play found.
#[test]
fn a_level_saved_in_play_takes_a_stamp_edited_since() {
    use super::stamp_apply::{project, spawn_turrets, transform_mut, translation, LEVEL};

    let mut project = project("save-in-play-over-a-stamp");
    let engine = EditorFrames::over(std::mem::take(&mut project.runtime));
    start_editing(&engine.runtime);
    let mut world = engine.world();
    let state = Arc::new(Mutex::new(EditorState::default()));
    let turret = spawn_turrets(&project, &mut world, 1).remove(0);
    let ids = [project.ids.barrel, project.ids.sight];
    let [barrel, sight] = ids.map(|inner| PersistentId::within(turret.id, inner));
    let kept = Vec3::new(0.0, 0.0, 7.0);
    let member = turret.member(&world, project.ids.sight);
    transform_mut(&mut world, member).translation = kept;
    engine.play(&mut world, &state);
    transform_mut(&mut world, turret.root).translation = Vec3::new(9.0, 0.0, 0.0);
    let edited = Vec3::new(5.0, 1.0, 0.0);
    project.edit_turret_file(|stamp| {
        let barrel = stamp.entity_with_id(project.ids.barrel).expect("there");
        let mut transform = stamp.get_mut::<Transform>(barrel).expect("placed");
        transform.translation = edited;
    });
    followed_stamps::hear_writes(&project.vfs);
    followed_stamps::settle(&engine.runtime, &mut world);
    assert_eq!(translation(world.inner_world(), barrel), edited, "premise");

    let mut opened = GameWorld::new();
    let mut pvfs = project.vfs.lock().expect("the project");
    let level = std::path::Path::new(LEVEL);
    assert!(crate::scene_io::save_scene_in_project(
        &mut pvfs, &world, level
    ));
    assert!(crate::scene_io::load_scene_in_project(
        &mut pvfs,
        &mut opened,
        LEVEL
    ));

    let opened = opened.inner_world();
    assert_eq!(translation(opened, turret.id), Vec3::ZERO, "the play's");
    assert_eq!(translation(opened, sight), kept, "an override is lost");
    assert_eq!(
        translation(opened, barrel),
        edited,
        "an override is made up"
    );
}

/// Does what `then` says on top of two checkpoints a game laid in its play, "Loot" and
/// "Trap" spawned since each.
fn lay_two(world: &mut GameWorld, then: impl FnOnce(&mut GameWorld)) {
    for name in ["Loot", "Trap"] {
        world.lay_checkpoint().expect("room");
        world.spawn((Transform::identity(), Name::new(name)));
    }
    then(world);
}

/// **Stop goes below what the game laid**: under the checkpoints of the play, one returned
/// to or not, or its return still on its way, is the scene Play found.
#[test]
fn stop_goes_below_what_the_game_laid() {
    for (returned, done) in [(false, false), (true, true), (true, false)] {
        let case = format!("returned to: {returned}, done before Stop: {done}");
        let engine = EditorFrames::new();
        let (mut world, state, root) = editing(&engine);
        let before = found(&world);
        engine.play(&mut world, &state);
        world.despawn(root);
        lay_two(&mut world, |world| {
            if returned {
                assert!(world.return_to_checkpoint());
            }
        });
        if done {
            engine.frame(&mut world, &state);
            assert_eq!(names(&world), ["Loot"], "premise, {case}");
            assert_eq!(play_mode(&state), PlayMode::Playing, "{case}");
        }
        assert_eq!(world.checkpoints(), 3, "premise, {case}");

        engine.press(Transport::Stop, &mut world, &state);

        assert!(!is_restoring(&state), "{case}");
        assert_eq!(found(&world), before, "{case}");
        assert_nothing_laid(&world);
        engine.settle(&mut world, &state);
        assert_eq!(found(&world), before, "{case}");
    }
}

/// **A return the game asks for ends no Stop**: the play goes on from its own
/// checkpoint, over the one Play laid.
#[test]
fn a_return_the_game_asks_for_ends_no_stop() {
    let engine = EditorFrames::new();
    let (mut world, state, _) = editing(&engine);
    engine.play(&mut world, &state);
    world.lay_checkpoint().expect("room");
    world.spawn((Transform::identity(), Name::new("Loot")));

    assert!(world.return_to_checkpoint());
    assert!(!finish_stop(&world, &state));
    engine.boundary(&mut world);
    assert!(!finish_stop(&world, &state));

    assert_eq!(play_mode(&state), PlayMode::Playing);
    assert_eq!(names(&world), ["Root"]);
    assert_eq!(world.checkpoints(), 2, "Play's, and the game's");
}

/// **Play again after a Stop is a fresh start**: round after round the same world, under
/// the same ids, with nothing left laid.
#[test]
fn play_again_after_a_stop_is_a_fresh_start() {
    let engine = EditorFrames::new();
    let (mut world, state, root) = editing(&engine);
    let lamp = author(&mut world, "Lamp");
    world.set_parent(lamp, Some(root));
    let before = found(&world);

    for round in 0..10 {
        engine.play(&mut world, &state);
        assert_eq!(world.checkpoints(), 1, "round {round}");
        assert_eq!(found(&world), before, "round {round}: Play changed it");
        for entity in world.iter_entities().collect::<Vec<_>>() {
            world.despawn(entity);
        }
        for _ in 0..3 {
            world.spawn((Transform::identity(), Name::new("Spawned in play")));
        }
        engine.frame(&mut world, &state);
        engine.press(Transport::Stop, &mut world, &state);

        assert!(!is_restoring(&state), "round {round}");
        assert_eq!(found(&world), before, "round {round}");
        assert_nothing_laid(&world);
    }
}
