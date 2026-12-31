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

//! The live imprints of a running world follow their stamps' files: a file
//! changes, frames run, and every imprint is on the new stamp, keeping what it
//! overrides. What is loaded, restored, laid or saved meanwhile stays in step.

use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::event::Channel;
use khora_core::math::Vec3;
use khora_core::problems::{Problem, ProblemSeverity};
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::Runtime;
use khora_data::ecs::{Name, Parent, Role, TickPhase, Transform, World};
use khora_data::scene::loading::LoadKind;
use khora_data::scene::{FollowRequest, SceneRecord, StampRevisions};
use khora_io::asset::CHANGE_BACKLOG;
use khora_io::levels::NoLevels;
use khora_io::scene_loads::install_scene_loading;

use super::assets_requested_off_the_frame::data_system;
use super::stamp_scenes::{entity, id, observed, renamed_sight};
use super::stamped_project::{
    asset, bytes, edited, rename, stamp_bytes, Engine, StampedProject, TOWER, TURRET,
};

/// Where the tests move a turret's barrel, which stands at `(0, 1, 0)`.
const PUSHED: Vec3 = Vec3::new(3.0, 1.0, 0.0);

/// The turret's members in one imprint.
struct Members {
    root: PersistentId,
    barrel: PersistentId,
    sight: PersistentId,
}

/// The members of the turret whose imprint's root is `root`.
fn members(project: &StampedProject, root: PersistentId) -> Members {
    Members {
        root,
        barrel: PersistentId::within(root, project.turret.barrel),
        sight: PersistentId::within(root, project.turret.sight),
    }
}

/// Lays a turret in `engine`'s world.
fn lay_turret(engine: &mut Engine, project: &StampedProject) -> Members {
    members(project, engine.lay(TURRET))
}

/// The turret with a lens on its root, its sight renamed; and the lens's id in it.
fn with_a_lens(project: &StampedProject) -> (SceneRecord, PersistentId) {
    let mut lens = None;
    let record = edited(&project.turret.record, |world| {
        rename(world, project.turret.sight, "Sight Mk2");
        let root = entity(world, project.turret.root);
        let added = world.spawn((
            Transform::from_translation(Vec3::new(0.0, 2.0, 0.0)),
            Name::new("Lens"),
        ));
        world.set_parent(added, Some(root));
        lens = Some(world.mark_authored(added).expect("authored"));
    });
    (record, lens.expect("the lens is added"))
}

/// Saves `record` as the turret's file, and announces it.
fn save_turret(engine: &Engine, project: &StampedProject, record: &SceneRecord) {
    project.write(TURRET, &stamp_bytes(record));
    engine.announce(TURRET);
}

/// The live entity of each member, all of them alive.
fn entities(engine: &Engine, turret: &Members) -> [EntityId; 3] {
    [turret.root, turret.barrel, turret.sight]
        .map(|member| engine.live(member).expect("the member lives"))
}

/// Whether `problem` says which stamp it is about: its file, or its id.
fn names_the_turret(problem: &Problem) -> bool {
    let id = asset(TURRET).to_string();
    [
        Some(&problem.message),
        problem.note.as_ref(),
        problem.module.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|text| text.contains(TURRET) || text.contains(&id))
}

/// **The follow is a boundary's work, after the scenes that land there**, run
/// whatever families are on.
#[test]
fn imprints_follow_at_the_boundary_after_the_scenes_land() {
    let follow = data_system("imprint_follow");
    assert_eq!(follow.phase, TickPhase::Boundary);
    assert!(
        follow.runs_after.contains(&"scene_intake"),
        "{:?}",
        follow.runs_after
    );
    assert!(matches!(follow.role, Role::Upkeep));
}

/// **Installing the scene loads holds one set of revisions**, a host's own when
/// it brought one, and the channel the follows are filed on.
#[test]
fn installing_the_scene_loads_holds_the_revisions_of_the_stamps() {
    let mut alone = Runtime::new();
    install_scene_loading(&mut alone);
    assert!(alone.resources.get::<Arc<StampRevisions>>().is_some());
    assert!(alone.resources.get::<Channel<FollowRequest>>().is_some());

    let own = Arc::new(StampRevisions::new());
    let mut hosted = Runtime::new();
    hosted.resources.insert(Arc::clone(&own));
    install_scene_loading(&mut hosted);
    let held = hosted.resources.get::<Arc<StampRevisions>>();
    assert!(held.is_some_and(|held| Arc::ptr_eq(held, &own)));
    let hub = hosted
        .resources
        .get::<Arc<khora_io::scene_loads::SceneLoadHub>>()
        .expect("filed");
    assert!(
        Arc::ptr_eq(hub.revisions(), &own),
        "the loads read the same"
    );
}

/// **An edited stamp reaches every live imprint, with no reload asked.** What
/// an imprint overrides stays, where it stands too, and every entity is the
/// one it was.
#[test]
fn an_edited_stamp_reaches_every_live_imprint() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let (plain, moved) = (
        lay_turret(&mut engine, &project),
        lay_turret(&mut engine, &project),
    );
    engine.place(moved.barrel, PUSHED);
    engine.place(moved.root, Vec3::new(8.0, 0.0, 0.0));
    let before = [&plain, &moved].map(|turret| entities(&engine, turret));

    let record = edited(&project.turret.record, |world| {
        rename(world, project.turret.sight, "Sight Mk2");
        let barrel = entity(world, project.turret.barrel);
        world
            .get_mut::<Transform>(barrel)
            .expect("placed")
            .translation = Vec3::new(0.0, 5.0, 0.0);
    });
    save_turret(&engine, &project, &record);
    engine.settle();

    for turret in [&plain, &moved] {
        assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk2"));
    }
    assert_eq!(engine.translation(plain.barrel), Vec3::new(0.0, 5.0, 0.0));
    assert_eq!(engine.translation(moved.barrel), PUSHED, "its own position");
    assert_eq!(engine.translation(moved.root), Vec3::new(8.0, 0.0, 0.0));
    assert_eq!(
        [&plain, &moved].map(|turret| entities(&engine, turret)),
        before,
        "an entity was made again"
    );
    assert_eq!(engine.imprint_problems(), [], "every stamp was followed");
}

/// **A member added to the stamp joins its imprints, and one removed leaves them.**
#[test]
fn a_member_added_joins_the_imprints_and_one_removed_leaves_them() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let turrets = [
        lay_turret(&mut engine, &project),
        lay_turret(&mut engine, &project),
    ];

    let (record, lens) = with_a_lens(&project);
    let record = edited(&record, |world| {
        let barrel = entity(world, project.turret.barrel);
        assert!(world.despawn(barrel));
    });
    save_turret(&engine, &project, &record);
    engine.settle();

    for turret in &turrets {
        let lens = PersistentId::within(turret.root, lens);
        assert_eq!(engine.name(lens).as_deref(), Some("Lens"));
        let parent = engine
            .live(lens)
            .and_then(|lens| engine.world.get::<Parent>(lens))
            .map(|parent| parent.0);
        assert_eq!(parent, engine.live(turret.root), "the lens hangs elsewhere");
        assert_eq!(engine.live(turret.barrel), None, "the barrel stays");
        assert!(engine.live(turret.sight).is_some());
    }
    assert_eq!(
        engine.world.iter_entities().count(),
        6,
        "three members each"
    );
}

/// **A stamp holding another follows it**: the turret's file changes, and the
/// turret in each live tower does, keeping what the tower's imprint overrides.
#[test]
fn an_imprint_follows_the_stamp_nested_in_its_own() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let towers = [engine.lay(TOWER), engine.lay(TOWER)];
    let turrets =
        towers.map(|tower| members(&project, PersistentId::within(tower, project.nested)));
    engine.place(turrets[1].barrel, PUSHED);
    let before = turrets.each_ref().map(|turret| entities(&engine, turret));

    let (record, lens) = with_a_lens(&project);
    save_turret(&engine, &project, &record);
    engine.settle();

    for turret in &turrets {
        assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk2"));
        let lens = PersistentId::within(turret.root, lens);
        assert_eq!(engine.name(lens).as_deref(), Some("Lens"));
    }
    assert_eq!(engine.translation(turrets[1].barrel), PUSHED);
    assert_eq!(
        turrets.each_ref().map(|turret| entities(&engine, turret)),
        before,
        "an entity was made again"
    );
}

/// **The imprints of a stamp that does not read stay as they were**, a problem
/// naming it; once its file is repaired they follow it, and the problem leaves.
#[test]
fn imprints_of_a_broken_stamp_stay_until_it_is_repaired() {
    let project = StampedProject::new();
    let whole = stamp_bytes(&renamed_sight(&project.turret));
    for (case, broken) in [
        ("cut short", &whole[..whole.len() * 2 / 3]),
        ("no scene at all", b"not a stamp".as_slice()),
    ] {
        project.write(TURRET, &stamp_bytes(&project.turret.record));
        let mut engine = Engine::over(&project);
        let turret = lay_turret(&mut engine, &project);
        engine.place(turret.barrel, PUSHED);
        let before = observed(&engine.world);

        project.write(TURRET, broken);
        engine.announce(TURRET);
        engine.settle();

        assert_eq!(
            observed(&engine.world),
            before,
            "{case}: an imprint changed"
        );
        let problems = engine.imprint_problems();
        assert!(
            problems.iter().any(names_the_turret),
            "{case}: no problem names the stamp: {problems:?}"
        );

        project.write(TURRET, &whole);
        engine.announce(TURRET);
        engine.settle();

        assert_eq!(
            engine.name(turret.sight).as_deref(),
            Some("Sight Mk2"),
            "{case}: the repaired stamp is not followed"
        );
        assert_eq!(engine.translation(turret.barrel), PUSHED, "{case}");
        assert_eq!(engine.imprint_problems(), [], "{case}: the problem stays");
    }
}

/// **A stamp's former file written back brings its former imprints back**, down
/// to the entities that never left.
#[test]
fn the_former_file_written_back_brings_the_former_imprints_back() {
    let project = StampedProject::new();
    let former = project.read(TURRET);
    let mut engine = Engine::over(&project);
    let (plain, moved) = (
        lay_turret(&mut engine, &project),
        lay_turret(&mut engine, &project),
    );
    engine.place(moved.barrel, PUSHED);
    let before = observed(&engine.world);
    let alive = [&plain, &moved].map(|turret| entities(&engine, turret));

    let (record, _) = with_a_lens(&project);
    save_turret(&engine, &project, &record);
    engine.settle();
    assert_ne!(observed(&engine.world), before, "the edit is followed");

    project.write(TURRET, &former);
    engine.announce(TURRET);
    engine.settle();

    assert_eq!(observed(&engine.world), before);
    assert_eq!(
        [&plain, &moved].map(|turret| entities(&engine, turret)),
        alive
    );
}

/// The scene file of a level holding one turret, its barrel pushed; and that turret.
fn level_with_a_turret(project: &StampedProject) -> (SceneFile, Members) {
    let mut engine = Engine::over(project);
    let turret = lay_turret(&mut engine, project);
    engine.place(turret.barrel, PUSHED);
    let file = engine
        .serialization()
        .save_world(&engine.world, SerializationGoal::EditorInterchange)
        .expect("the level saves");
    (file, turret)
}

/// Asserts `resident` and `loaded` follow one stamp: both on the last edit, then on the next.
fn assert_in_step(
    engine: &mut Engine,
    project: &StampedProject,
    resident: &Members,
    loaded: &Members,
) {
    for turret in [resident, loaded] {
        assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk2"));
    }
    let next = edited(&project.turret.record, |world| {
        rename(world, project.turret.sight, "Sight Mk3");
    });
    save_turret(engine, project, &next);
    engine.settle();
    for turret in [resident, loaded] {
        assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk3"));
    }
    assert_eq!(engine.translation(loaded.barrel), PUSHED, "its override");
}

/// **A scene read before a follow and landing after it lands on the stamp
/// followed**: never two revisions of one stamp in one world.
#[test]
fn a_scene_load_in_flight_across_a_follow_lands_on_the_stamp_followed() {
    let project = StampedProject::new();
    let (level, loaded) = level_with_a_turret(&project);
    let mut engine = Engine::over(&project);
    let resident = lay_turret(&mut engine, &project);

    let ticket = engine.file(LoadKind::Add(bytes(&level)));
    let in_flight = engine.prepare_loads();
    save_turret(&engine, &project, &renamed_sight(&project.turret));
    engine.settle();
    assert_eq!(engine.name(resident.sight).as_deref(), Some("Sight Mk2"));
    assert_eq!(engine.live(loaded.root), None, "the load is in flight");

    engine.receive(in_flight);
    engine.settle();

    engine.assert_landed(ticket);
    assert_in_step(&mut engine, &project, &resident, &loaded);
}

/// **A scene landing at the boundary of a follow prepared without it is brought
/// to the same stamp.**
#[test]
fn a_scene_landing_with_a_follow_ends_on_the_stamp_followed() {
    let project = StampedProject::new();
    let (level, loaded) = level_with_a_turret(&project);
    let mut engine = Engine::over(&project);
    let resident = lay_turret(&mut engine, &project);
    let ticket = engine.file(LoadKind::Add(bytes(&level)));
    let load = engine.prepare_loads();

    save_turret(&engine, &project, &renamed_sight(&project.turret));
    engine.on_the_frame();
    engine.on_the_frame();
    let follow = engine.prepare_follows();
    engine.receive(load);
    engine.receive(follow);
    engine.settle();

    engine.assert_landed(ticket);
    assert_in_step(&mut engine, &project, &resident, &loaded);
}

/// **A snapshot restored after its stamp was edited brings back what was
/// authored, on the edited stamp**, as Stop does after an edit made in play.
#[test]
fn a_snapshot_restored_after_an_edit_follows_the_edited_stamp() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let turret = lay_turret(&mut engine, &project);
    engine.place(turret.barrel, PUSHED);
    let floor = engine
        .world
        .spawn((Transform::identity(), Name::new("Floor")));
    let floor = engine.world.mark_authored(floor).expect("authored");
    let snapshot = engine
        .serialization()
        .save_world(&engine.world, SerializationGoal::FastestLoad)
        .expect("the snapshot is taken");

    // What play does is gone at Stop; the stamp's edit is a file, and stays.
    engine.place(turret.sight, Vec3::new(9.0, 9.0, 9.0));
    let bullet = engine
        .world
        .spawn((Transform::identity(), Name::new("Bullet")));
    let bullet = id(&engine.world, bullet);
    let (record, lens) = with_a_lens(&project);
    save_turret(&engine, &project, &record);
    engine.settle();
    assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk2"));

    let ticket = engine.file(LoadKind::Replace(bytes(&snapshot)));
    engine.settle();

    engine.assert_landed(ticket);
    assert_eq!(engine.name(floor).as_deref(), Some("Floor"));
    assert_eq!(engine.live(bullet), None, "what play made stays");
    assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk2"));
    assert_eq!(
        engine
            .name(PersistentId::within(turret.root, lens))
            .as_deref(),
        Some("Lens")
    );
    assert_eq!(engine.translation(turret.barrel), PUSHED, "authored before");
    assert_eq!(
        engine.translation(turret.sight),
        Vec3::new(0.0, 0.0, 1.0),
        "moved in play"
    );
}

/// **An imprint laid while a follow is under way ends on the stamp followed**:
/// one of the stamp being followed, and one of a stamp the follow never read.
#[test]
fn an_imprint_laid_while_a_follow_is_under_way_ends_on_the_new_stamp() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let resident = lay_turret(&mut engine, &project);
    save_turret(&engine, &project, &renamed_sight(&project.turret));
    engine.on_the_frame();
    engine.on_the_frame();
    let follow = engine.prepare_follows();

    let laid = lay_turret(&mut engine, &project);
    let tower = engine.lay(TOWER);
    let nested = members(&project, PersistentId::within(tower, project.nested));
    engine.receive(follow);
    engine.settle();

    for (which, turret) in [
        ("the one there", &resident),
        ("the one laid", &laid),
        ("the tower's", &nested),
    ] {
        assert_eq!(
            engine.name(turret.sight).as_deref(),
            Some("Sight Mk2"),
            "{which}"
        );
    }
}

/// Asserts what `save` files between the turret's edit and the follow loads as
/// the world once it followed, at every frame of the way there.
fn assert_a_save_loses_nothing(
    project: &StampedProject,
    make: impl Fn(&mut Engine),
    save: impl Fn(&Engine) -> LoadKind,
) {
    let former = project.read(TURRET);
    let (record, lens) = with_a_lens(project);
    for frames in 0..3 {
        project.write(TURRET, &former);
        let mut engine = Engine::over(project);
        make(&mut engine);
        save_turret(&engine, project, &record);
        for _ in 0..frames {
            engine.frame();
        }
        let saved = save(&engine);
        engine.settle();
        let followed = observed(&engine.world);

        let mut opened = Engine::over(project);
        let ticket = opened.file(saved);
        opened.settle();

        opened.assert_landed(ticket);
        assert_eq!(
            observed(&opened.world),
            followed,
            "saved {frames} frames after the edit"
        );
        let lenses = |world: &World| {
            let names = world.iter_entities().filter_map(|e| world.get::<Name>(e));
            names.filter(|name| name.as_str() == "Lens").count()
        };
        assert!(
            lenses(&opened.world) > 0,
            "saved {frames} frames after the edit: the member {lens:?} reads as destroyed"
        );
    }
}

/// **A scene saved between the change of a stamp's file and the follow loses
/// nothing**: opened again, it holds the member the stamp gained and what the
/// imprint overrides.
#[test]
fn a_scene_saved_before_the_follow_loses_nothing() {
    let project = StampedProject::new();
    let make = |engine: &mut Engine| {
        let turret = lay_turret(engine, &project);
        engine.place(turret.barrel, PUSHED);
    };
    assert_a_save_loses_nothing(&project, make, |engine| {
        let file = engine
            .serialization()
            .save_world(&engine.world, SerializationGoal::EditorInterchange)
            .expect("the scene saves");
        LoadKind::Replace(bytes(&file))
    });
}

/// **A game saved between the change of a stamp's file and the follow loses
/// nothing**, of the level's imprint as of the one the game made.
#[test]
fn a_game_saved_before_the_follow_loses_nothing() {
    let project = StampedProject::new();
    let (level, turret) = level_with_a_turret(&project);
    let level_id = asset("scenes/level.kscene");
    let make = |engine: &mut Engine| {
        engine.file(LoadKind::Replace(bytes(&level)));
        engine.settle();
        engine.place(turret.barrel, Vec3::new(3.0, 1.0, 9.0));
        engine.lay_in_play(TURRET);
    };
    assert_a_save_loses_nothing(&project, make, |engine| {
        let save = engine
            .serialization()
            .save_game(
                &engine.world,
                level_id,
                &level,
                SerializationGoal::EditorInterchange,
            )
            .expect("the game saves");
        LoadKind::Game {
            save: bytes(&save),
            level: Some((level_id, bytes(&level))),
            levels: Arc::new(NoLevels),
            without: Vec::new(),
        }
    });
}

/// **A stamp changed among more files than the announcements hold is still
/// followed**: what was lost of them is read again, the stamps in use too.
#[test]
fn a_stamp_changed_among_many_files_is_followed() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let turret = lay_turret(&mut engine, &project);

    save_turret(&engine, &project, &renamed_sight(&project.turret));
    for texture in 0..=CHANGE_BACKLOG {
        engine.announce(&format!("textures/{texture}.png"));
    }
    engine.settle();

    assert_eq!(engine.name(turret.sight).as_deref(), Some("Sight Mk2"));
}

/// **What a follow adapted is told while the world holds the imprint**, as a warning:
/// here, a barrel moved in the scene and taken off the stamp.
#[test]
fn what_a_follow_adapted_is_told_until_its_imprint_goes() {
    let project = StampedProject::new();
    let mut engine = Engine::over(&project);
    let turret = lay_turret(&mut engine, &project);
    engine.place(turret.barrel, PUSHED);
    let record = edited(&project.turret.record, |world| {
        let barrel = entity(world, project.turret.barrel);
        assert!(world.despawn(barrel));
    });
    save_turret(&engine, &project, &record);
    engine.settle();
    let told = engine.imprint_problems();
    assert!(!told.is_empty(), "the push lost is not told");
    assert!(
        (told.iter()).all(|problem| problem.severity == ProblemSeverity::Warning),
        "{told:?}"
    );

    let all: Vec<EntityId> = engine.world.iter_entities().collect();
    for entity in all {
        engine.world.despawn(entity);
    }
    engine.settle();

    assert_eq!(
        engine.imprint_problems(),
        [],
        "told of a world that is gone"
    );
}
