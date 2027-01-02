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

//! Criterion benchmarks of the ECS core: walking and writing columns, seeing
//! what changed, making and changing entities, compaction, the hierarchy, and
//! going back to a laid sheet.

use criterion::{criterion_group, BatchSize, Criterion};
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_data::ecs::{
    ActiveEvents, AudioSource, Changed, ComponentKey, EcsMaintenance, GlobalTransform, Light, Name,
    RigidBody, Transform, Without, World,
};
use std::hint::black_box;

use super::sized;

/// The entities a walk goes through.
const WALKED: usize = 100_000;

/// The entities a structural change is made to.
const CHANGED: usize = 10_000;

/// Returns a world of `count` entities of eight signatures over three domains, and the entities.
fn mixed(count: usize) -> (World, Vec<EntityId>) {
    let mut world = World::new();
    let entities = (0..count).map(|index| {
        let at = Transform::from_translation(Vec3::new(index as f32, 0.0, 0.0));
        let entity = world.spawn((at, GlobalTransform::identity()));
        if index % 2 == 0 {
            world
                .add_component(entity, RigidBody::default())
                .expect("adds");
        }
        if index % 4 < 2 {
            world.add_component(entity, Light::default()).expect("adds");
        }
        if index % 8 < 4 {
            world
                .add_component(entity, Name::new("rock"))
                .expect("adds");
        }
        entity
    });
    let entities = entities.collect();
    settle(&mut world);
    (world, entities)
}

/// Compacts `world` until nothing is left to move.
fn settle(world: &mut World) {
    let mut maintenance = EcsMaintenance::with_budget(usize::MAX);
    maintenance.tick(world);
    while maintenance.last_compacted_count() > 0 {
        maintenance.tick(world);
    }
}

/// Walking the rows of queries of every shape.
fn walks(c: &mut Criterion) {
    let mut world = None;
    let mut group = c.benchmark_group("ECS walk, 100k entities");
    group.sample_size(20);
    group.bench_function("one column written", |b| {
        let (world, _) = world.get_or_insert_with(|| mixed(sized(WALKED)));
        b.iter(|| {
            for mut place in world.query_mut::<&mut Transform>() {
                place.translation.y += 1.0;
            }
        });
    });
    group.bench_function("one column read, another of its domain written", |b| {
        let (world, _) = world.get_or_insert_with(|| mixed(sized(WALKED)));
        b.iter(|| {
            for (place, mut global) in world.query_mut::<(&Transform, &mut GlobalTransform)>() {
                global.0 = khora_core::math::affine_transform::AffineTransform(place.to_mat4());
            }
        });
    });
    group.bench_function("three domains joined", |b| {
        let (world, _) = world.get_or_insert_with(|| mixed(sized(WALKED)));
        b.iter(|| {
            let rows = world.query::<(&Transform, &RigidBody, &Light)>();
            black_box(
                rows.map(|(at, body, _)| at.translation.x * body.mass)
                    .sum::<f32>(),
            )
        });
    });
    group.bench_function("without a component", |b| {
        let (world, _) = world.get_or_insert_with(|| mixed(sized(WALKED)));
        b.iter(|| black_box(world.query::<(&Transform, Without<RigidBody>)>().count()));
    });
    group.bench_function("each entity's component by its id", |b| {
        let (world, entities) = world.get_or_insert_with(|| mixed(sized(WALKED)));
        b.iter(|| {
            let places = entities.iter().filter_map(|&e| world.get::<Transform>(e));
            black_box(places.map(|at| at.translation.x).sum::<f32>())
        });
    });
    group.bench_function("each entity's component written by its id", |b| {
        let (world, entities) = world.get_or_insert_with(|| mixed(sized(WALKED)));
        b.iter(|| {
            for &entity in entities.iter() {
                if let Some(mut place) = world.get_mut::<Transform>(entity) {
                    place.translation.x += 1.0;
                }
            }
        });
    });
    group.finish();
}

/// Writing a watched component, and finding which rows changed.
fn changes(c: &mut Criterion) {
    let watched = || {
        let (mut world, entities) = mixed(sized(WALKED));
        world.observe(ComponentKey::of::<Transform>());
        (world, entities)
    };
    let mut group = c.benchmark_group("ECS changes, 100k entities");
    group.sample_size(20);
    group.bench_function("a watched column written", |b| {
        let (mut world, _) = watched();
        b.iter(|| {
            for mut place in world.query_mut::<&mut Transform>() {
                place.translation.y += 1.0;
            }
        });
    });
    for (name, moved) in [
        ("none found", 0),
        ("one in a hundred found", sized(WALKED) / 100),
    ] {
        group.bench_function(name, |b| {
            let (mut world, entities) = watched();
            let quiet = world.current_tick();
            world.end_run();
            for &entity in entities.iter().step_by(100).take(moved) {
                if let Some(mut place) = world.get_mut::<Transform>(entity) {
                    place.translation.y += 1.0;
                }
            }
            b.iter(|| black_box(world.query::<Changed<Transform>>().since(quiet).count()));
        });
    }
    group.finish();
}

/// A change made to the entities of a world.
type Change = fn(&mut World, &[EntityId]);

/// Changing what each entity of a world holds, or whether it is there.
fn structure(c: &mut Criterion) {
    let mut group = c.benchmark_group("ECS structure, 10k entities");
    group.sample_size(20);
    group.bench_function("spawned", |b| {
        b.iter_batched_ref(
            World::new,
            |world| {
                for _ in 0..sized(CHANGED) {
                    let place = (Transform::identity(), GlobalTransform::identity());
                    world.spawn((place.0, place.1, RigidBody::default()));
                }
            },
            BatchSize::LargeInput,
        );
    });
    let changes: [(&str, Change); 6] = [
        ("despawned", |world, entities| {
            for &entity in entities {
                world.despawn(entity);
            }
        }),
        ("a component of a new domain added", |world, entities| {
            for &entity in entities {
                world
                    .add_component(entity, AudioSource::default())
                    .expect("adds");
            }
        }),
        ("a component of a held domain added", |world, entities| {
            for &entity in entities.iter().step_by(2) {
                world.add_component(entity, ActiveEvents).expect("adds");
            }
        }),
        ("a component removed", |world, entities| {
            for &entity in entities {
                world
                    .remove_component::<GlobalTransform>(entity)
                    .expect("removes");
            }
        }),
        ("half despawned, then compacted", |world, entities| {
            for &entity in entities.iter().step_by(2) {
                world.despawn(entity);
            }
            settle(world);
        }),
        (
            "hung under a hundred parents, then despawned",
            |world, entities| {
                let (parents, children) = entities.split_at(100);
                for (index, &child) in children.iter().enumerate() {
                    world.set_parent(child, Some(parents[index % 100]));
                }
                for &parent in parents {
                    world.despawn_subtree(parent);
                }
            },
        ),
    ];
    for (name, change) in changes {
        group.bench_function(name, |b| {
            b.iter_batched_ref(
                || mixed(sized(CHANGED)),
                |(world, entities)| change(world, entities),
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();
}

/// Going back to a sheet once every entity of the world moved.
fn sheets(c: &mut Criterion) {
    let mut group = c.benchmark_group("ECS sheet, 10k entities");
    group.sample_size(20);
    group.bench_function("wiped, all moved", |b| {
        b.iter_batched_ref(
            || {
                let (mut world, _) = mixed(sized(CHANGED));
                world.lay_sheet();
                for mut place in world.query_mut::<&mut Transform>() {
                    place.translation.y += 1.0;
                }
                world
            },
            |world| assert!(world.wipe_sheet().is_some()),
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

criterion_group!(benches, walks, changes, structure, sheets);
