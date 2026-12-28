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

//! A save written from a photo of a world, once the world went on, is the save the world
//! itself gave when the photo was taken.

use khora_core::asset::AssetUUID;
use khora_core::math::{Quaternion, Vec3};
use khora_core::physics::RigidBodyHandle;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    AssetRef, AudioListener, BodyMotion, Camera, EcsMaintenance, FieldKind, GlobalTransform, Light,
    Name, RigidBody, ScriptRole, SimulatedTransform, Transform,
};
use khora_data::flow::companion::companion_row;
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    capture_save, capture_save_reporting, capture_world_reporting, expand, lay_stamp, lay_stamp_at,
    write_save_file, NoStamps, SaveRecord, Sheet, StampSource,
};

use super::declared_components::{attach, declare_behavior, field, set_field, state_of};
use super::edits_over_domains::{edit, edited_world, Lcg};
use super::sample::{sample_world, suspended_snapshot, GUARD};
use super::sheet_edits::names_in;
use super::stamp_sample::{turret, Library};
use super::*;

/// A save, and what it says it left out.
type Saved = (SaveRecord, Vec<ReportEntry>);

fn saved(world: &World, level: &SceneRecord, stamps: &dyn StampSource) -> Saved {
    capture_save_reporting(world, AssetUUID::new_v5("levels/one"), level, stamps)
        .unwrap_or_else(|e| panic!("the game does not save: {e}"))
}

/// Photographs `world`, saves it, has it go on, then saves the photo: fails unless both
/// saves, their files and the scenes captured from the two are the same. Returns the save.
#[track_caller]
fn saves_alike(world: &mut World, level: &SceneRecord, stamps: &dyn StampSource) -> Saved {
    let photo = world.photo();
    let of_the_world = saved(world, level, stamps);
    let scene = capture_world_reporting(world).expect("the scene captures");

    go_on(world);

    assert_ne!(
        capture_world_reporting(world).expect("the scene captures"),
        scene,
        "the world went on"
    );
    let of_the_photo = saved(&photo, level, stamps);
    assert_eq!(of_the_photo, of_the_world, "a game save");
    for (name, encoding) in every_encoding() {
        let file = |save| write_save_file(save, encoding).expect("the save is written");
        let [ours, its] = [&of_the_photo.0, &of_the_world.0].map(file);
        assert_eq!(ours.payload, its.payload, "{name}: byte for byte");
    }
    let photographed = capture_world_reporting(&photo).expect("the scene captures");
    assert_eq!(photographed, scene, "a scene");
    of_the_world
}

/// Changes, moves or removes every entity of `world`, one way or another.
fn go_on(world: &mut World) {
    let entities: Vec<EntityId> = world.iter_entities().collect();
    let first = entities.first().copied();
    for (n, entity) in entities.into_iter().enumerate() {
        match n % 4 {
            0 => {
                world.despawn(entity);
            }
            1 => {
                world.set_parent(entity, first);
                let _ = world.remove_component::<Name>(entity);
            }
            _ => {
                let _ = world.add_component(entity, AudioListener);
            }
        }
        if let Some(mut place) = world.get_mut::<Transform>(entity) {
            place.translation = Vec3::new(-900.0, n as f32, 0.0);
        }
    }
    world.spawn((Transform::identity(), Name::new("made since")));
    EcsMaintenance::with_budget(64).tick(world);
}

fn author_all(world: &mut World) {
    let entities: Vec<EntityId> = world.iter_entities().collect();
    for entity in entities {
        world.mark_authored(entity).expect("alive");
    }
}

/// Every kind of component a scene records, a guard's script stopped halfway, and an
/// imprint whose stamp is not to be found: against a level that holds it all, and none.
#[test]
fn a_save_of_a_photo_equals_a_save_of_the_world() {
    let play = || {
        let (mut world, cast) = sample_world();
        author_all(&mut world);
        let level = capture_world(&world).expect("the level captures");
        set_field(
            &mut world,
            cast.guard,
            GUARD,
            "speed",
            ScriptValue::Float(9.0),
        );
        world.get_mut::<Light>(cast.child).expect("lit").enabled = false;
        world.set_parent(cast.panel, Some(cast.root));
        assert!(world.despawn(cast.grandchild));
        let made = world.spawn((Transform::identity(), Name::new("Made in play")));
        world.set_parent(made, Some(cast.body));
        (world, level)
    };
    let (mut world, level) = play();
    let (save, _) = saves_alike(&mut world, &level, &NoStamps);
    assert!(!save.sheet.traits.is_empty() && !save.sheet.drawn.entities.is_empty());
    assert_eq!(save.sheet.erased.len(), 1, "the grandchild");

    let (mut world, _) = play();
    let (save, _) = saves_alike(&mut world, &SceneRecord::default(), &NoStamps);
    assert_eq!(save.sheet.drawn.entities.len(), 6, "every entity is drawn");
}

#[test]
fn a_photo_is_saved_with_its_children_in_their_order() {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new("Root")));
    let children = ["a", "b", "c", "d"].map(|name| world.spawn(Name::new(name)));
    for child in children {
        assert!(world.set_parent(child, Some(root)));
    }
    author_all(&mut world);
    let level = capture_world(&world).expect("the level captures");
    // Hung again, each goes last: `a` and `c` end behind `b` and `d`.
    for child in [children[0], children[2]] {
        assert!(world.set_parent(child, None));
        assert!(world.set_parent(child, Some(root)));
    }

    let (save, _) = saves_alike(&mut world, &level, &NoStamps);
    assert!(!save.sheet.orders.is_empty(), "the order changed");
}

/// A behavior's fields and its state as a sequence left it, part-way.
#[test]
fn a_photo_is_saved_with_the_state_of_its_scripts() {
    let mut world = World::new();
    let speed = field("speed", FieldKind::Float, ScriptValue::Float(1.0));
    declare_behavior(&mut world, "Scout", "ai/scout.erg", vec![speed]);
    let scout = world.spawn((Transform::identity(), Name::new("Scout")));
    attach(&mut world, scout, "Scout", ScriptValue::Unit);
    author_all(&mut world);
    let level = capture_world(&world).expect("the level captures");
    set_field(&mut world, scout, "Scout", "speed", ScriptValue::Float(4.0));
    let state = companion_row(&suspended_snapshot(scout)).expect("a companion's fields");
    let state = ScriptValue::Struct(state);
    attach(&mut world, scout, &state_of("Scout"), state);

    let (save, _) = saves_alike(&mut world, &level, &NoStamps);
    let names = names_in(&save.sheet);
    assert!(names.contains("Scout") && names.contains("Scout#state"));
}

/// The entity a script system runs on is in a game save, and in no scene.
#[test]
fn a_photo_is_saved_with_the_entities_of_its_systems() {
    let mut world = World::new();
    let hero = world.spawn((Transform::identity(), Name::new("Hero")));
    world.mark_authored(hero).expect("alive");
    let level = capture_world(&world).expect("the level captures");
    let count = field("count", FieldKind::Int, ScriptValue::Int(0));
    let score = declare_behavior(&mut world, "Score", "rules/score.erg", vec![count]);
    let role = ScriptRole::System {
        module: "rules/score.erg".to_owned(),
        order: 0,
    };
    world.set_script_role(score, Some(role));
    let own = world.spawn(());
    let id = PersistentId::named("system:Score");
    world.set_persistent_id(own, id);
    attach(&mut world, own, "Score", ScriptValue::Unit);
    set_field(&mut world, own, "Score", "count", ScriptValue::Int(12));

    let (save, _) = saves_alike(&mut world, &level, &NoStamps);
    assert_eq!(save.sheet.drawn.entities, [id]);
}

/// One body moved by the simulation, one asleep where the level put it, one under a parent
/// drawn away from its own place: what resumes is told from the photo alone.
#[test]
fn a_photo_is_saved_with_the_physics_to_resume() {
    let mut world = World::new();
    let above = Vec3::new(0.0, 5.0, 0.0);
    let parent = world.spawn((Transform::identity(), GlobalTransform::at_position(above)));
    let bodies = [Vec3::X, Vec3::Y, Vec3::Z].map(|at| {
        world.spawn((
            Transform::from_translation(at),
            GlobalTransform::at_position(at),
            RigidBody::new_dynamic(1.0),
        ))
    });
    assert!(world.set_parent(bodies[2], Some(parent)));
    author_all(&mut world);
    let level = capture_world(&world).expect("the level captures");
    let moving = BodyMotion {
        linear: Vec3::new(3.0, 0.0, 0.0),
        ..BodyMotion::default()
    };
    let asleep = BodyMotion {
        asleep: true,
        ..BodyMotion::default()
    };
    let simulated = [
        (Vec3::new(4.0, 0.0, 0.0), moving),
        (Vec3::Y, asleep),
        // Where its parent took it.
        (Vec3::Z + above, asleep),
    ];
    for (n, (at, motion)) in simulated.into_iter().enumerate() {
        let pose = SimulatedTransform::from_parts(at, Quaternion::IDENTITY);
        world.add_component(bodies[n], pose).expect("new");
        world.add_component(bodies[n], motion).expect("new");
        let mut body = world.get_mut::<RigidBody>(bodies[n]).expect("a body");
        body.handle = Some(RigidBodyHandle(n as u64 + 1));
    }

    let moved = world.persistent_id(bodies[0]).expect("alive");

    let (save, _) = saves_alike(&mut world, &level, &NoStamps);
    let resumed: Vec<_> = (save.sheet.added.pages.iter())
        .filter(|page| {
            page.components
                .iter()
                .any(|name| name == "SimulatedTransform")
        })
        .flat_map(|page| page.rows.iter().copied())
        .collect();
    assert_eq!(resumed, [moved]);
}

#[test]
fn a_photo_is_saved_without_what_was_made_in_code_and_says_so() {
    let mut world = World::new();
    let authored = AssetRef::<Mesh>::Asset(AssetUUID::new());
    let hero = world.spawn((Transform::identity(), Name::new("Hero"), authored));
    let other = world.spawn((Transform::identity(), Name::new("Other")));
    author_all(&mut world);
    let level = capture_world(&world).expect("the level captures");
    let made = || AssetRef::<Mesh>::Made(AssetUUID::new());
    assert!(world.set_component(hero, made()));
    world.add_component(other, made()).expect("new");
    let expected = [hero, other].map(|entity| world.persistent_id(entity));

    let (save, left_out) = saves_alike(&mut world, &level, &NoStamps);
    assert!(!names_in(&save.sheet).contains("AssetRef<Mesh>"));
    let mut named: Vec<_> = left_out.iter().map(|entry| entry.entity).collect();
    named.sort();
    let mut expected = expected.to_vec();
    expected.sort();
    assert_eq!(named, expected);
    assert!(left_out
        .iter()
        .all(|entry| entry.kind == ReportKind::NotSaved));
}

/// A nudge under a value's tolerance is no difference; the component a check watches is
/// written whole beside the field that moved.
#[test]
fn a_photo_is_saved_under_the_tolerances_and_the_checks_of_its_components() {
    let mut world = World::new();
    let lamp = world.spawn((Transform::identity(), Light::point()));
    let eye = world.spawn((
        Transform::identity(),
        Camera::new_perspective(1.0, 0.1, 100.0),
    ));
    author_all(&mut world);
    let level = capture_world(&world).expect("the level captures");
    world
        .get_mut::<Transform>(lamp)
        .expect("placed")
        .translation
        .x = 5e-5;

    let nudged = saved(&world, &level, &NoStamps).0;
    assert!(nudged.sheet.is_empty(), "a nudge: {:?}", nudged.sheet);
    world.get_mut::<Camera>(eye).expect("an eye").z_near = 0.5;

    let (save, _) = saves_alike(&mut world, &level, &NoStamps);
    assert_eq!(names_in(&save.sheet), ["Camera"].into());
    assert_eq!(save.sheet.witnesses.entities.len(), 1);
}

/// How many random games are played, and saved from a photo.
const GAMES: u64 = 40;

/// A random level holding imprints of `stamp`, as its file reads, and the game it starts.
fn started(rng: &mut Lcg, stamp: AssetUUID, library: &Library) -> (SceneRecord, World) {
    let mut authored = edited_world(rng);
    for _ in 0..rng.below(3) {
        lay_stamp(&mut authored, stamp, library).expect("the turret is laid");
    }
    for step in 30..30 + rng.below(15) {
        edit(&mut authored, rng, step);
    }
    author_all(&mut authored);
    let scene = super::stamp_sample::save(&authored, library);
    (expand(&scene, library).expect("expands"), authored)
}

#[test]
fn a_photo_of_any_game_is_saved_as_the_game_was() {
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret().record);
    for seed in 0..GAMES {
        let mut rng = Lcg(seed);
        let (level, mut world) = started(&mut rng, stamp, &library);
        for step in 100..100 + rng.below(40) {
            if rng.below(8) == 0 {
                let root = world.reserver().reserve();
                lay_stamp_at(&mut world, root, stamp, &library).expect("the turret is laid");
            } else {
                edit(&mut world, &mut rng, step);
            }
        }

        let photo = world.photo();
        let expected = saved(&world, &level, &library);
        for step in 200..230 {
            edit(&mut world, &mut rng, step);
        }

        assert_eq!(saved(&photo, &level, &library), expected, "game {seed}");
    }
}

/// A game save compares a world with its level as [`Sheet::between`] compares two records.
#[test]
fn a_game_save_holds_the_sheet_between_the_two_records() {
    for seed in 0..GAMES {
        let mut rng = Lcg(seed);
        let mut world = edited_world(&mut rng);
        let level = capture_world(&world).expect("the level captures");
        for step in 100..100 + rng.below(40) {
            edit(&mut world, &mut rng, step);
        }
        let now = capture_world(&world).expect("the world captures");

        let save = capture_save(&world, AssetUUID::new(), &level, &NoStamps).expect("saves");

        assert_eq!(save.sheet, Sheet::between(&level, &now), "game {seed}");
        assert_eq!(save.imprints, [], "game {seed}");
    }
}
