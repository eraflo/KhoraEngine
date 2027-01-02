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

//! What a save or an imprint keeps of an entity whose components are spread
//! over several domains, whichever of them were added, changed or removed.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::physics::BodyType;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    AudioListener, AudioSource, Component, EcsMaintenance, FieldKind, Light, Name, RigidBody,
    Transform,
};
use khora_data::scene::{
    capture_save, compose, lay_stamp, prepare_game, read_save_file, write_save_file, NoStamps,
};

use super::declared_components::{attach, declare_behavior, field, set_field, with_fields};
use super::stamp_sample::{open, save, turret, Library};
use super::*;

/// A behavior, stored in a fourth domain.
pub(super) const PATROL: &str = "Patrol";

/// A small deterministic generator.
pub(super) struct Lcg(pub(super) u64);
impl Lcg {
    pub(super) fn below(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % below
    }
}

/// Takes `C` off `entity` if it holds one, gives it `value` otherwise.
fn toggle<C: Component>(world: &mut World, entity: EntityId, value: C) {
    if world.remove_component::<C>(entity).is_err() {
        world.add_component(entity, value).expect("not held");
    }
}

/// Edits an entity of `world` picked by `rng`, in one of the domains it can be in.
pub(super) fn edit(world: &mut World, rng: &mut Lcg, step: usize) {
    let mut live: Vec<EntityId> = world.iter_entities().collect();
    if live.is_empty() {
        world.spawn(Name::new("the first again"));
        return;
    }
    live.sort_by_key(|entity| entity.index);
    let entity = live[rng.below(live.len())];
    let place = Transform::from_translation(Vec3::new(step as f32, 1.0, 2.0));
    match rng.below(14) {
        0 => {
            world.spawn((place, Name::new("made"), Light::point(), AudioListener));
        }
        1 => {
            world.spawn(());
        }
        2 if live.len() > 2 => {
            world.despawn_subtree(entity);
        }
        3 => {
            let parent = live[rng.below(live.len())];
            world.set_parent(entity, (parent != entity).then_some(parent));
        }
        4 => toggle(world, entity, place),
        5 => toggle(world, entity, Name::new(format!("named {step}"))),
        6 => toggle(world, entity, Light::point()),
        7 => toggle(world, entity, AudioListener),
        8 => toggle(world, entity, AudioSource::default()),
        9 => toggle(
            world,
            entity,
            RigidBody {
                body_type: BodyType::Static,
                ..RigidBody::default()
            },
        ),
        10 => {
            world.set_component(entity, place);
            if let Some(mut light) = world.get_mut::<Light>(entity) {
                light.enabled = !light.enabled;
            }
        }
        11 => {
            let key = world.components().key_named(PATROL).expect("declared");
            if !world.remove_component_by_key(entity, key) {
                attach(world, entity, PATROL, with_fields(&[]));
                let speed = ScriptValue::Float(step as f32);
                set_field(world, entity, PATROL, "speed", speed);
            }
        }
        12 => {
            let _ = world.remove_component_domain::<Light>(entity);
        }
        _ => {
            EcsMaintenance::with_budget(1).tick(world);
        }
    }
}

/// Fails unless `back` holds what `world` does, each parent's children in the same order.
pub(super) fn assert_came_back(world: &World, back: &World, context: &str) {
    assert_same_world(world, back, context);
    let map = entity_map(world, back);
    for (&entity, &twin) in &map {
        let children = |world: &World, parent| {
            let listed = world.get::<Children>(parent);
            listed.map_or(Vec::new(), |children| children.0.clone())
        };
        let expected: Vec<EntityId> = children(world, entity).iter().map(|c| map[c]).collect();
        assert_eq!(children(back, twin), expected, "{context}: in order");
    }
}

/// Declares [`PATROL`] in `world`.
pub(super) fn declare_patrol(world: &mut World) {
    let speed = field("speed", FieldKind::Float, ScriptValue::Float(1.0));
    declare_behavior(world, PATROL, "ai/patrol.erg", vec![speed]);
}

/// A world of a few edited entities, all authored.
pub(super) fn edited_world(rng: &mut Lcg) -> World {
    let mut world = World::new();
    declare_patrol(&mut world);
    for _ in 0..4 {
        world.spawn((Transform::identity(), Light::point(), AudioListener));
    }
    for step in 0..30 {
        edit(&mut world, rng, step);
    }
    let entities: Vec<EntityId> = world.iter_entities().collect();
    for entity in entities {
        world.mark_authored(entity).expect("authored");
    }
    world
}

#[test]
fn a_game_save_restores_any_edits_over_several_domains() {
    for seed in 0..60 {
        let mut rng = Lcg(seed);
        let mut world = edited_world(&mut rng);
        let base = capture_world(&world).expect("captures");
        for step in 100..100 + rng.below(40) {
            edit(&mut world, &mut rng, step);
        }

        let scene = AssetUUID::new();
        let saved = capture_save(&world, scene, &base, &NoStamps).expect("saves");
        assert_eq!(
            capture_save(&world, scene, &base, &NoStamps).expect("saves"),
            saved,
            "seed {seed}: one world, one save"
        );
        for (name, encoding) in every_encoding() {
            let file = write_save_file(&saved, encoding).expect("the save is written");
            let read = read_save_file(&file).expect("the save is read");
            let mut dst = World::new();
            compose(&base, &read, &NoStamps)
                .and_then(|record| prepare_game(&mut dst, &record))
                .unwrap_or_else(|e| panic!("seed {seed}, {name}: {e}"))
                .commit(&mut dst, Identity::Keep);
            assert_came_back(&world, &dst, &format!("seed {seed}, {name}"));
        }
    }
}

#[test]
fn a_scene_saved_again_after_a_load_is_the_same_bytes() {
    for seed in 0..60 {
        let world = edited_world(&mut Lcg(seed));
        let record = capture_world(&world).expect("captures");
        assert_eq!(capture_world(&world).expect("captures"), record);
        for (name, encoding) in every_encoding() {
            let (loaded, _) = reload(&world, name, encoding);
            assert_came_back(&world, &loaded, &format!("seed {seed}, {name}"));
            let (reloaded, _) = reload(&loaded, name, encoding);
            let bytes = |world: &World| {
                let record = capture_world(world).expect("captures");
                encoding.encode(&record).expect("encodes")
            };
            assert_eq!(bytes(&loaded), bytes(&reloaded), "seed {seed}, {name}");
        }
    }
}

#[test]
fn an_imprint_keeps_any_edits_over_several_domains() {
    let turret = turret();
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, turret.record);
    for seed in 0..60 {
        let mut rng = Lcg(seed);
        let mut world = World::new();
        declare_patrol(&mut world);
        lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
        for step in 0..1 + rng.below(30) {
            edit(&mut world, &mut rng, step);
        }

        let loaded = open(&save(&world, &library), &library);

        assert_came_back(&world, &loaded, &format!("seed {seed}"));
    }
}
