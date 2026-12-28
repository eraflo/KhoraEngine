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

//! A scene opens again, holding what its world held, whatever its entities went through.
//!
//! Taking components of several domains off one by one, or a domain at once, must
//! leave nothing pointing at a row that is gone, nor save a component the entity
//! gave up.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_data::ecs::{AssetRef, EcsMaintenance, Light, Name, Transform, World};
use khora_data::scene::snapshot::{prepare_snapshot, write_snapshot};
use khora_data::scene::{apply, capture_world, Identity};

/// The mesh `n` names.
fn mesh(n: u32) -> AssetRef<Mesh> {
    AssetRef::Asset(AssetUUID::new_v5(&format!("{n}.obj")))
}

/// The transform `n` places at.
fn at(n: u32) -> Transform {
    Transform::from_translation(Vec3::new(n as f32, 0.0, 0.0))
}

/// What an entity holds, each component told by a number.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Held {
    transform: Option<u32>,
    mesh: Option<u32>,
    light: bool,
    name: bool,
}

/// What `entity` holds in `world`; a mesh none of the first `made` names is `u32::MAX`.
fn held(world: &World, entity: EntityId, made: u32) -> Held {
    Held {
        transform: world.get::<Transform>(entity).map(|t| t.translation.x as u32),
        mesh: world.get::<AssetRef<Mesh>>(entity).map(|held| {
            (0..=made)
                .find(|n| matches!((held, mesh(*n)), (AssetRef::Asset(a), AssetRef::Asset(b)) if *a == b))
                .unwrap_or(u32::MAX)
        }),
        light: world.get::<Light>(entity).is_some(),
        name: world.get::<Name>(entity).is_some(),
    }
}

/// `world` saved and loaded back as a scene, then as a snapshot.
fn reopened(world: &World) -> [World; 2] {
    let mut from_record = World::new();
    apply(
        &mut from_record,
        &capture_world(world).expect("the world saves"),
        Identity::Keep,
    )
    .expect("the scene opens again");
    let mut from_snapshot = World::new();
    let file =
        write_snapshot(world, &khora_data::scene::NoStamps).expect("the world is snapshotted");
    prepare_snapshot(&mut from_snapshot, file)
        .expect("the snapshot is read back")
        .commit(&mut from_snapshot, Identity::Keep);
    [from_record, from_snapshot]
}

/// Asserts `entity` holds `expected` in `world` and in every world it reopens as.
fn assert_reopens_holding(world: &World, entity: EntityId, expected: Held, made: u32) {
    assert_eq!(held(world, entity, made), expected, "in the running world");
    let id = world.persistent_id(entity).expect("its identity");
    for (form, loaded) in ["a scene", "a snapshot"].iter().zip(reopened(world)) {
        let there = loaded.entity_with_id(id).expect("it is loaded");
        assert_eq!(held(&loaded, there, made), expected, "reopened from {form}");
    }
}

/// **A scene opens again after an entity lost every component and took some back.**
#[test]
fn a_scene_reopens_after_an_entity_was_emptied_and_filled_again() {
    let mut world = World::new();
    let entity = world.spawn((at(1), mesh(1)));
    world
        .remove_component::<AssetRef<Mesh>>(entity)
        .expect("a mesh");
    world
        .remove_component::<Transform>(entity)
        .expect("a transform");
    world.add_component(entity, at(2)).expect("it takes one");
    world.add_component(entity, mesh(2)).expect("it takes one");

    let expected = Held {
        transform: Some(2),
        mesh: Some(2),
        ..Held::default()
    };
    assert_reopens_holding(&world, entity, expected, 2);
}

/// **An emptied entity never takes over the row of another.**
///
/// Maintenance moves another entity's row to where its last row was; the
/// component it takes next joins its own, not that one.
#[test]
fn an_emptied_entity_does_not_take_another_ones_row() {
    let mut world = World::new();
    let emptied = world.spawn((at(1), mesh(1)));
    world
        .remove_component::<AssetRef<Mesh>>(emptied)
        .expect("a mesh");
    let other = world.spawn(at(9));
    world
        .remove_component::<Transform>(emptied)
        .expect("a transform");
    EcsMaintenance::new().tick(&mut world);
    world.add_component(emptied, mesh(2)).expect("it takes one");

    let of_emptied = Held {
        mesh: Some(2),
        ..Held::default()
    };
    let of_other = Held {
        transform: Some(9),
        ..Held::default()
    };
    assert_reopens_holding(&world, emptied, of_emptied, 2);
    assert_reopens_holding(&world, other, of_other, 2);
}

/// **A component given up with its domain is not saved, and can be taken back.**
#[test]
fn a_domain_given_up_is_not_saved() {
    let mut world = World::new();
    let entity = world.spawn((at(1), mesh(1)));
    world
        .remove_component_domain::<Transform>(entity)
        .expect("a spatial row");
    let without = Held {
        mesh: Some(1),
        ..Held::default()
    };
    assert_reopens_holding(&world, entity, without, 1);

    world.add_component(entity, at(2)).expect("it takes one");
    let taken_back = Held {
        transform: Some(2),
        ..without
    };
    assert_reopens_holding(&world, entity, taken_back, 2);
}

/// **Whatever its entities went through, a world reopens holding the same.**
///
/// Components of three domains come and go, entities too, with maintenance in
/// between; the world is reopened every few steps.
#[test]
fn a_world_reopens_the_same_after_any_changes() {
    const STEPS: usize = 1_500;
    const STEPS_BETWEEN_SAVES: usize = 10;

    let mut world = World::new();
    let mut live: Vec<(EntityId, Held)> = Vec::new();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below
    };
    let mut made = 0;
    let mut maintenance = EcsMaintenance::with_budget(1);
    for step in 0..STEPS {
        made += 1;
        let n = made;
        let change = if live.len() < 3 { next(3) } else { next(16) };
        match change {
            0 => live.push((
                world.spawn((at(n), mesh(n))),
                Held {
                    transform: Some(n),
                    mesh: Some(n),
                    ..Held::default()
                },
            )),
            1 => live.push((
                world.spawn((mesh(n), Light::default(), Name::new("lamp"))),
                Held {
                    mesh: Some(n),
                    light: true,
                    name: true,
                    ..Held::default()
                },
            )),
            2 => live.push((
                world.spawn(at(n)),
                Held {
                    transform: Some(n),
                    ..Held::default()
                },
            )),
            3 => {
                let (entity, _) = live.swap_remove(next(live.len()));
                assert!(world.despawn(entity));
            }
            4 | 5 => {
                maintenance.tick(&mut world);
            }
            6 => {
                let at = next(live.len());
                let (entity, held) = &mut live[at];
                let gone = world.remove_component_domain::<Transform>(*entity);
                assert!(gone.is_some() || held.transform.is_none());
                held.transform = None;
                held.name = world.get::<Name>(*entity).is_some();
            }
            change => {
                let index = next(live.len());
                let (entity, held) = &mut live[index];
                let entity = *entity;
                match change % 4 {
                    0 => {
                        if held.transform.take().is_some() {
                            world.remove_component::<Transform>(entity).expect("held");
                        } else {
                            world.add_component(entity, at(n)).expect("not held");
                            held.transform = Some(n);
                        }
                    }
                    1 => {
                        if held.mesh.take().is_some() {
                            world
                                .remove_component::<AssetRef<Mesh>>(entity)
                                .expect("held");
                        } else {
                            world.add_component(entity, mesh(n)).expect("not held");
                            held.mesh = Some(n);
                        }
                    }
                    2 => {
                        if held.light {
                            world.remove_component::<Light>(entity).expect("held");
                        } else {
                            world
                                .add_component(entity, Light::default())
                                .expect("not held");
                        }
                        held.light = !held.light;
                    }
                    _ => {
                        if held.name {
                            world.remove_component::<Name>(entity).expect("held");
                        } else {
                            world
                                .add_component(entity, Name::new("lamp"))
                                .expect("not held");
                        }
                        held.name = !held.name;
                    }
                }
            }
        }

        for (entity, expected) in &live {
            assert_eq!(held(&world, *entity, made), *expected, "step {step}");
        }
        if step % STEPS_BETWEEN_SAVES == 0 {
            let ids: Vec<_> = live
                .iter()
                .map(|(entity, _)| world.persistent_id(*entity).expect("its identity"))
                .collect();
            for loaded in reopened(&world) {
                for (id, (_, expected)) in ids.iter().zip(&live) {
                    let there = loaded.entity_with_id(*id).expect("it is loaded");
                    assert_eq!(
                        held(&loaded, there, made),
                        *expected,
                        "step {step}, reopened"
                    );
                }
            }
        }
    }
}
