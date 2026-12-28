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

//! Whose motion a body starts with: its author's when it is given in play, its
//! game's when it is loaded; and `Simulated`, the marker that tells them apart.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_data::ecs::{
    BodyMotion, BodyOrigin, Collider, RigidBody, SerializableRigidBody, Simulated,
    SimulatedTransform, Transform, World,
};
use khora_data::scene::snapshot::{prepare_snapshot, write_snapshot};
use khora_data::scene::{
    capture_save, capture_world, compose, prepare_game, Identity, NoStamps, SceneRecord,
    TraitColumn,
};

use super::rig::{Rig, HALF};

/// How a body is thrown when its game starts, and how one put in its place is.
const FIRST: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const SECOND: Vec3 = Vec3::new(0.0, 0.0, 6.0);

/// How far two speeds may be apart after a frame, which only gravity changes.
const CLOSE: f32 = 0.35;

fn thrown(velocity: Vec3) -> RigidBody {
    let mut body = RigidBody::new_dynamic(8.0);
    body.initial_velocity = velocity;
    body
}

fn crate_collider() -> Collider {
    Collider::new_box(Vec3::new(HALF, HALF, HALF))
}

/// A crate high in the air, thrown at [`FIRST`].
fn spawn_flying(rig: &mut Rig) -> EntityId {
    let at = Transform::from_translation(Vec3::new(0.0, 200.0, 0.0));
    rig.spawn_body(at, thrown(FIRST), crate_collider())
}

/// `playing` saved over an empty level and loaded in a session of its own, and
/// `entity` in it.
fn save_and_load(playing: &Rig, entity: EntityId) -> (Rig, EntityId) {
    let level = SceneRecord::default();
    let save = capture_save(&playing.world, AssetUUID::new(), &level, &NoStamps)
        .unwrap_or_else(|error| panic!("the game does not save: {error}"));
    let mut world = World::new();
    compose(&level, &save, &NoStamps)
        .and_then(|record| prepare_game(&mut world, record))
        .unwrap_or_else(|error| panic!("the game does not load: {error}"))
        .commit(&mut world, Identity::Keep);
    let id = playing.world.persistent_id(entity).expect("a live entity");
    let twin = world.entity_with_id(id).expect("the game holds it");
    (Rig::of(world), twin)
}

fn is_marked(rig: &Rig, entity: EntityId) -> bool {
    rig.world.get::<Simulated>(entity).is_some()
}

/// Asserts `entity` moves as a body just started at [`SECOND`] does.
#[track_caller]
fn assert_starts_anew(rig: &Rig, entity: EntityId, how: &str) {
    let velocity = rig.velocity(entity);
    assert!(
        (velocity - SECOND).length() < CLOSE,
        "{how}: the new body starts at {velocity:?}, its author said {SECOND:?}"
    );
}

/// A body put in another's place in play starts as its author says, not with
/// the motion of the one it replaces, however it is put there.
#[test]
fn a_body_replaced_in_play_starts_with_its_own_velocity() {
    type Replace = fn(&mut World, EntityId);
    let ways: [(&str, Replace); 2] = [
        ("written over", |world, entity| {
            *world.get_mut::<RigidBody>(entity).expect("a body") = thrown(SECOND);
        }),
        ("removed and added", |world, entity| {
            let _ = world.remove_component::<RigidBody>(entity);
            world
                .add_component(entity, thrown(SECOND))
                .expect("a live entity");
        }),
    ];
    for (how, replace) in ways {
        let mut rig = Rig::new();
        let flying = spawn_flying(&mut rig);
        rig.frames(60);
        let falling = rig.velocity(flying);
        assert!(falling.y < -5.0, "premise: it falls, at {falling:?}");

        replace(&mut rig.world, flying);
        rig.frame();

        assert_starts_anew(&rig, flying, how);
    }
}

/// A loaded body goes on as its game left it; replaced afterwards, the new one
/// starts as its author says, from the frame after the load or later.
#[test]
fn a_loaded_body_replaced_in_play_starts_anew() {
    let mut playing = Rig::new();
    let flying = spawn_flying(&mut playing);
    playing.frames(60);
    let saved_at = playing.velocity(flying);
    for frames in [1, 20] {
        let (mut loaded, twin) = save_and_load(&playing, flying);
        loaded.frame();
        let resumed = loaded.velocity(twin);
        assert!(
            (resumed - saved_at).length() < CLOSE,
            "loaded, the body moves at {resumed:?}; its game left it at {saved_at:?}"
        );
        loaded.frames(frames - 1);

        *loaded
            .world
            .get_mut::<RigidBody>(twin)
            .expect("a simulated body") = thrown(SECOND);
        loaded.frame();

        assert_starts_anew(&loaded, twin, "after a load");
    }
}

/// A game saved twice over goes on each time: a load leaves nothing that makes
/// the next one start its bodies again.
#[test]
fn a_body_goes_on_through_a_second_save_and_load() {
    let mut playing = Rig::new();
    let flying = spawn_flying(&mut playing);
    playing.frames(30);
    let (mut once, twin) = save_and_load(&playing, flying);
    once.frames(30);
    let saved_at = once.velocity(twin);

    let (mut twice, twin) = save_and_load(&once, twin);
    twice.frame();

    let resumed = twice.velocity(twin);
    assert!(
        (resumed - saved_at).length() < CLOSE,
        "it moves at {resumed:?}; the second save left it at {saved_at:?}"
    );
}

/// The marker says what this world's provider was given: no scene, no game save
/// and no snapshot holds it, or a loaded body would start again.
#[test]
fn the_marker_of_a_simulated_body_is_never_saved() {
    let mut rig = Rig::new();
    let flying = spawn_flying(&mut rig);
    rig.world.mark_authored(flying).expect("a live entity");
    let level = capture_world(&rig.world).expect("the level is captured");
    let made = spawn_flying(&mut rig);
    rig.frames(30);
    assert!(is_marked(&rig, flying) && is_marked(&rig, made), "premise");

    let scene = capture_world(&rig.world).expect("the scene is captured");
    let save = capture_save(&rig.world, AssetUUID::new(), &level, &NoStamps).expect("saves");
    let sheet = &save.sheet;
    for part in [&scene, &sheet.drawn, &sheet.added, &sheet.witnesses] {
        for page in &part.pages {
            let marker = page.components.iter().find(|name| *name == "Simulated");
            assert_eq!(marker, None);
        }
    }
    let of_marker = |column: &TraitColumn| column.component == "Simulated";
    assert!(!sheet.traits.iter().any(of_marker));

    let snapshot =
        write_snapshot(&rig.world, &khora_data::scene::NoStamps).expect("the world is snapshotted");
    let mut restored = World::new();
    prepare_snapshot(&mut restored, snapshot)
        .unwrap_or_else(|error| panic!("the snapshot is refused: {error}"))
        .commit(&mut restored, Identity::Keep);
    assert_eq!(restored.query::<&RigidBody>().count(), 2, "premise");
    assert_eq!(restored.query::<&Simulated>().count(), 0);
}

/// Without a body, nothing of its simulation is left on the entity, whatever
/// the body's kind; given one again, it starts as its author says.
#[test]
fn a_removed_body_leaves_no_marker() {
    let kinds: [(&str, RigidBody); 2] = [
        ("a dynamic body", thrown(FIRST)),
        ("a static body", RigidBody::new_static()),
    ];
    for (kind, body) in kinds {
        let mut rig = Rig::new();
        let at = Transform::from_translation(Vec3::new(0.0, 200.0, 0.0));
        let entity = rig.spawn_body(at, body, crate_collider());
        rig.frames(5);
        assert!(is_marked(&rig, entity), "premise: {kind} is simulated");

        let _ = rig.world.remove_component::<RigidBody>(entity);
        rig.frames(2);

        assert!(!is_marked(&rig, entity), "{kind}: the marker stays");
        assert!(rig.world.get::<BodyMotion>(entity).is_none(), "{kind}");
        let pose = rig.world.get::<SimulatedTransform>(entity);
        assert!(pose.is_none(), "{kind}");

        rig.world
            .add_component(entity, thrown(SECOND))
            .expect("a live entity");
        rig.frame();
        assert_starts_anew(&rig, entity, kind);
    }
}

/// A character lives on without its body, and nothing of that body stays: one it
/// is given after a load starts as its author says, not with the lost one's motion.
#[test]
fn a_character_that_lost_its_body_keeps_nothing_of_it() {
    let mut rig = Rig::new();
    let character = rig.spawn_character(Vec3::new(0.0, 200.0, 0.0));
    rig.world
        .add_component(character, thrown(FIRST))
        .expect("a live entity");
    rig.frames(60);
    assert!(is_marked(&rig, character), "premise: its body is simulated");
    let _ = rig.world.remove_component::<RigidBody>(character);
    rig.frames(2);

    let (mut loaded, twin) = save_and_load(&rig, character);
    loaded.frames(2);
    loaded
        .world
        .add_component(twin, thrown(SECOND))
        .expect("a live entity");
    loaded.frame();
    assert_starts_anew(&loaded, twin, "given to a character after a load");

    assert!(!is_marked(&rig, character), "the marker stays");
    let motion = rig.world.get::<BodyMotion>(character);
    assert!(motion.is_none(), "the motion stays: {motion:?}");
}

/// A body as a script makes one: read from the record of its value.
fn scripted(velocity: Vec3) -> RigidBody {
    let body = RigidBody::from(SerializableRigidBody::from(thrown(velocity)));
    assert_eq!(body.origin, BodyOrigin::Read, "premise: a record gave it");
    body
}

/// Takes `entity`'s body off and gives it `body`, within one frame.
fn give_another(world: &mut World, entity: EntityId, body: RigidBody) {
    let _ = world.remove_component::<RigidBody>(entity);
    world.add_component(entity, body).expect("a live entity");
}

/// A game loaded, its body replaced, and saved again before any frame ran: the second
/// load throws the new body as its author says.
#[test]
fn a_loaded_body_replaced_then_saved_before_a_frame_starts_anew() {
    let mut playing = Rig::new();
    let flying = spawn_flying(&mut playing);
    playing.frames(60);
    let (mut loaded, twin) = save_and_load(&playing, flying);
    *loaded.world.get_mut::<RigidBody>(twin).expect("a body") = thrown(SECOND);

    let (mut again, twin) = save_and_load(&loaded, twin);
    again.frame();

    assert_starts_anew(&again, twin, "replaced, then saved before a frame");
}

/// A loaded body edited before the first frame is the same body: it goes on, and so
/// does the game saved again before that frame.
#[test]
fn a_loaded_body_only_edited_before_the_first_frame_goes_on() {
    let mut playing = Rig::new();
    let flying = spawn_flying(&mut playing);
    playing.frames(60);
    let saved_at = playing.velocity(flying);
    let (mut loaded, twin) = save_and_load(&playing, flying);
    loaded
        .world
        .get_mut::<RigidBody>(twin)
        .expect("a body")
        .mass = 20.0;
    let (mut again, second_twin) = save_and_load(&loaded, twin);

    for (what, rig, entity) in [
        ("edited", &mut loaded, twin),
        ("edited, then saved again", &mut again, second_twin),
    ] {
        rig.frame();
        let resumed = rig.velocity(entity);
        assert!(
            (resumed - saved_at).length() < CLOSE,
            "{what}: the body moves at {resumed:?}; its game left it at {saved_at:?}"
        );
        let mass = rig.world.get::<RigidBody>(entity).expect("a body").mass;
        assert_eq!(mass, 20.0, "{what}");
    }
}

/// A script takes a body off and gives another in one frame: the new one starts as the
/// script says, in the running game and in one saved before the next frame.
#[test]
fn a_body_a_script_replaced_in_one_frame_starts_anew() {
    let mut playing = Rig::new();
    let flying = spawn_flying(&mut playing);
    playing.frames(60);
    give_another(&mut playing.world, flying, scripted(SECOND));

    let (mut loaded, twin) = save_and_load(&playing, flying);
    playing.frame();
    assert_starts_anew(&playing, flying, "replaced by a script");
    loaded.frame();
    assert_starts_anew(&loaded, twin, "replaced by a script, then saved");
}
