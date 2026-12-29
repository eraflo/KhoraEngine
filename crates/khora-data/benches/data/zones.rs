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

//! What zones cost: one leaving the world and coming back, a level landing, and queries over
//! many of them.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use criterion::{criterion_group, Criterion};
use khora_core::ecs::ZoneId;
use khora_core::math::Vec3;
use khora_data::ecs::{EcsMaintenance, GlobalTransform, Name, RigidBody, Transform, World};
use khora_data::scene::{capture_world, prepare_with, Identity, SceneRecord};

/// How many entities each world here holds.
const ENTITIES: usize = 100_000;

/// Returns a world of `count` zones, their entities spawned in turn, its pages settled.
fn world_of(count: usize) -> World {
    let zones: Vec<ZoneId> = (0..count).map(zone).collect();
    let mut world = World::new();
    for index in 0..ENTITIES {
        world.set_active_zone(Some(zones[index % count]));
        let place = (Transform::identity(), GlobalTransform::identity());
        match index / count % 4 {
            0 => world.spawn((place.0, place.1, RigidBody::default())),
            1 => world.spawn((place.0, place.1, Name::new("rock"))),
            _ => world.spawn(place),
        };
    }
    world.set_active_zone(None);
    let mut maintenance = EcsMaintenance::new();
    for _ in 0..500 {
        maintenance.tick(&mut world);
    }
    world
}

fn zone(number: usize) -> ZoneId {
    ZoneId::named(&format!("zone {number}"))
}

fn leaving_and_back(c: &mut Criterion) {
    let mut group = c.benchmark_group("A zone among 100k entities");
    group.sample_size(20);
    for count in [10, 100, 1000] {
        let held = ENTITIES / count;
        let mut world = world_of(count);
        group.bench_function(format!("{held} taken out"), |b| {
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let start = Instant::now();
                    let out = world.take_zone_out(zone(0));
                    spent += start.elapsed();
                    assert!(world.put_zone_in(out).is_ok());
                }
                spent
            })
        });
        group.bench_function(format!("{held} put back in"), |b| {
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let out = world.take_zone_out(zone(0));
                    let start = Instant::now();
                    let back = world.put_zone_in(out).is_ok();
                    spent += start.elapsed();
                    assert!(back);
                }
                spent
            })
        });
    }
    group.finish();
}

/// Returns the record of a level of `count` entities.
fn level_of(count: usize) -> Arc<SceneRecord> {
    let mut world = World::new();
    for index in 0..count {
        let place = Transform::from_translation(Vec3::new(index as f32, 0.0, 0.0));
        let name = Name::new(format!("rock {index}"));
        let entity = match index % 4 {
            0 => world.spawn((place, name, RigidBody::default())),
            _ => world.spawn((place, name)),
        };
        world.mark_authored(entity);
    }
    Arc::new(capture_world(&world).expect("captures"))
}

/// Times the commit alone: the level is prepared before it, for a world made for it.
fn landing(c: &mut Criterion) {
    let mut group = c.benchmark_group("A level prepared off the frame");
    group.sample_size(10);
    // Preparing costs many times what is measured, and runs as many times.
    group.warm_up_time(Duration::from_millis(200));
    group.measurement_time(Duration::from_millis(200));
    for count in [1_000, 10_000] {
        let level = level_of(count);
        group.bench_function(format!("{count} entities land"), |b| {
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let mut world = World::new();
                    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
                    let prepared = prepare_with(&catalog, hold, Arc::clone(&level));
                    let prepared = prepared.expect("prepares");
                    let start = Instant::now();
                    let applied = prepared.commit(&mut world, Identity::Keep);
                    spent += start.elapsed();
                    assert_eq!(applied.entities.len(), count);
                }
                spent
            })
        });
    }
    group.finish();
}

fn queries(c: &mut Criterion) {
    let mut group = c.benchmark_group("Queries over 100k entities");
    group.sample_size(20);
    for count in [1, 10, 100, 1000] {
        let world = world_of(count);
        group.bench_function(format!("{count} zones"), |b| {
            b.iter(|| {
                let places = world.query::<(&Transform, &GlobalTransform)>();
                black_box(places.map(|(place, _)| place.translation.x).sum::<f32>())
            })
        });
    }
    group.finish();
}

criterion_group!(benches, leaving_and_back, landing, queries);
