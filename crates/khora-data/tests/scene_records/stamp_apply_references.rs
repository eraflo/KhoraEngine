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

//! An imprint's references written back into its stamp: to a member, to
//! the scene, to an entity of the author's — the stamp names only what it
//! holds.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::script::ScriptValue;
use khora_data::ecs::{Light, Name, Transform};
use khora_data::scene::{apply_to_stamp, capture_subtree, lay_stamp, ImprintOf};

use super::declared_components::{attach, field_of, set_field};
use super::stamp_apply::{component, placed};
use super::stamp_sample::*;
use super::*;

/// The entity the `aim` field of `entity`'s turret behavior names, if it
/// names one.
fn aim(world: &World, entity: EntityId) -> Option<EntityId> {
    match field_of(world, entity, TURRET, "aim")? {
        ScriptValue::Entity(target) => Some(target),
        _ => None,
    }
}

/// `entity`'s turret behavior, aiming at `target`.
fn aim_at(world: &mut World, entity: EntityId, target: EntityId) {
    set_field(world, entity, TURRET, "aim", ScriptValue::Entity(target));
}

/// A member aiming at another member is applied as the stamp aiming at its
/// own entity: the barrel, by its id in the stamp.
#[test]
fn applying_a_reference_to_a_member_names_the_stamps_own_entity() {
    let mut placed = placed();
    let barrel = placed.member(placed.turret.barrel);
    aim_at(&mut placed.world, placed.root, barrel);

    let written = placed.apply(component(placed.root, TURRET));

    let stamp = open(&written, &placed.library);
    assert_eq!(
        aim(&stamp, entity(&stamp, placed.turret.root)),
        Some(entity(&stamp, placed.turret.barrel))
    );
}

/// A member aiming at an entity of the scene is applied as aiming at
/// nothing of the stamp: the stamp cannot hold the scene's entity.
#[test]
fn applying_a_reference_to_a_scene_entity_names_none_of_the_stamp() {
    let mut placed = placed();
    let lone = placed
        .world
        .spawn((Transform::identity(), Name::new("Lone")));
    placed.world.mark_authored(lone).expect("authored");
    aim_at(&mut placed.world, placed.root, lone);

    let written = placed.apply(component(placed.root, TURRET));

    let stamp = open(&written, &placed.library);
    let target = aim(&stamp, entity(&stamp, placed.turret.root));
    assert!(
        target.is_none_or(|target| stamp.persistent_id(target).is_none()),
        "the stamp aims at one of its own: {target:?}"
    );
}

/// The stamp made from a turret the author built in the scene keeps that
/// turret's identities, and the turret stays in the scene. The author hangs
/// the scene's barrel under the imprint and aims the imprint at it: the
/// barrel is the author's entity, not the imprint's, so the stamp aims at
/// nothing of its own — an id the scene and the stamp share is still the
/// scene's entity.
#[test]
fn applying_a_reference_to_an_author_entity_sharing_a_stamp_id_names_none_of_the_stamp() {
    let mut world = World::new();
    declare_turret(&mut world);
    let root = world.spawn((Transform::identity(), Name::new("Turret"), Light::point()));
    let barrel = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
        Name::new("Barrel"),
    ));
    world.set_parent(barrel, Some(root));
    attach(&mut world, root, TURRET, ScriptValue::Unit);
    let root_id = world.mark_authored(root).expect("authored");
    let barrel_id = world.mark_authored(barrel).expect("authored");
    let stamp = AssetUUID::new();
    let library = Library::default().with(
        stamp,
        capture_subtree(&world, root).expect("the turret captures"),
    );
    let imprint = lay_stamp(&mut world, stamp, &library).expect("the turret instantiates");
    world.set_parent(barrel, Some(imprint));
    aim_at(&mut world, imprint, barrel);

    let written = apply_to_stamp(
        &world,
        &ImprintOf {
            root: imprint,
            stamp,
        },
        &component(imprint, TURRET),
        &library,
    )
    .unwrap_or_else(|e| panic!("the apply is refused: {e}"));

    let opened = open(&written, &library);
    assert_ne!(
        aim(&opened, entity(&opened, root_id)),
        Some(entity(&opened, barrel_id)),
        "the author's barrel became the stamp's own"
    );
}
