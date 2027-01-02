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

//! What a game save costs: the frame it is asked for in, the frames after, and off the frame.

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{criterion_group, Criterion};
use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_core::script::{ErgonType, ScriptValue};
use khora_data::ecs::{
    ComponentProvenance, FieldKind, GlobalTransform, Name, PackedField, PackedLayout,
    RuntimeComponentDecl, SemanticDomain, Transform, World,
};
use khora_data::scene::{capture_save, capture_world, compose, NoStamps};

use super::sized;

/// Returns a level of `count` rocks, one in ten without a name.
fn level(count: usize) -> (World, Vec<EntityId>) {
    let mut world = World::new();
    let rocks = (0..count).map(|index| {
        let mut place = Transform::identity();
        place.translation = Vec3::new(index as f32, 0.0, 0.0);
        let shown = GlobalTransform::identity();
        if index % 10 == 0 {
            world.spawn((place, shown))
        } else {
            world.spawn((place, shown, Name::new(format!("rock {index}"))))
        }
    });
    let rocks = rocks.collect();
    (world, rocks)
}

/// Returns what `timed` takes on average, `before` and the drop of what it gave left out.
fn only<T>(runs: u64, mut before: impl FnMut() -> T, mut timed: impl FnMut(&T)) -> Duration {
    let mut spent = Duration::ZERO;
    for _ in 0..runs {
        let given = before();
        let start = Instant::now();
        timed(&given);
        spent += start.elapsed();
    }
    spent
}

fn move_all(world: &mut World) {
    for mut place in world.query_mut::<&mut Transform>() {
        place.translation.y += 1.0;
    }
}

fn on_the_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("Game save, on the frame");
    group.sample_size(20);
    for count in [10_000, 100_000] {
        let mut world = None;
        group.bench_function(format!("photo of {count}, all moved since the last"), |b| {
            let world = world.get_or_insert_with(|| level(sized(count)).0);
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    move_all(world);
                    let start = Instant::now();
                    let photo = world.photo();
                    spent += start.elapsed();
                    black_box(&photo);
                }
                spent
            })
        });
        for held in [false, true] {
            let title = format!("move {count}, a photo held: {held}");
            group.bench_function(title, |b| {
                let world = world.get_or_insert_with(|| level(sized(count)).0);
                let world = std::cell::RefCell::new(world);
                b.iter_custom(|runs| {
                    let photo = || held.then(|| world.borrow_mut().photo());
                    only(runs, photo, |_| move_all(&mut world.borrow_mut()))
                })
            });
        }
    }
    group.finish();
}

fn off_the_frame(c: &mut Criterion) {
    let mut group = c.benchmark_group("Game save, off the frame");
    group.sample_size(10);
    for moved in [0, 100, 10_000] {
        group.bench_function(format!("10000 entities, {moved} moved"), |b| {
            let (mut world, rocks) = level(sized(10_000));
            let below = capture_world(&world).expect("captures");
            for rock in &rocks[..sized(moved)] {
                if let Some(mut place) = world.get_mut::<Transform>(*rock) {
                    place.translation.z += 1.0;
                }
            }
            let (photo, id) = (world.photo(), AssetUUID::new());
            b.iter(|| capture_save(&photo, id, &below, &NoStamps).expect("saves"))
        });
    }
    group.finish();
}

/// Returns a level whose one entity holds a grid of `side` rows, each cell counted from `first`.
fn grid_level(side: usize) -> (World, impl Fn(&mut World, i64)) {
    let ty = ErgonType::Array(Box::new(ErgonType::Array(Box::new(ErgonType::Int))));
    let field = PackedField {
        name: "cells".to_owned(),
        kind: FieldKind::of(&ty),
        default: ScriptValue::Array(Vec::new()),
    };
    let mut world = World::new();
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Grid".to_owned(),
            domain: SemanticDomain::Script,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::typed(vec![field], vec![ty]).expect("a valid layout"),
        })
        .expect("the name is free");
    let key = world.components().key_named("Grid").expect("declared");
    let entity = world.spawn(Transform::identity());
    world
        .add_runtime_component(entity, key, &ScriptValue::Struct([].into()))
        .expect("the entity holds none");
    let fill = move |world: &mut World, first: i64| {
        let row = |row: usize| (0..side).map(move |cell| first + (row * side + cell) as i64);
        let rows =
            (0..side).map(|index| ScriptValue::Array(row(index).map(ScriptValue::Int).collect()));
        let cells = ScriptValue::Array(rows.collect());
        let mut grid = world.row_mut(entity, key).expect("it holds one");
        grid.set_field(0, &cells).expect("the cells fit");
    };
    (world, fill)
}

/// A save opened over its level, both having rewritten every row of one list of lists.
fn over_an_edited_level(c: &mut Criterion) {
    let mut group = c.benchmark_group("Game save, over an edited level");
    group.sample_size(10);
    group.bench_function("a grid of 256 by 256 both rewrote", |b| {
        let (mut world, fill) = grid_level(sized(256));
        let mut level = |first| {
            fill(&mut world, first);
            capture_world(&world).expect("captures")
        };
        let (was, today) = (level(0), level(1_000_000));
        fill(&mut world, 2_000_000);
        let save = capture_save(&world, AssetUUID::new(), &was, &NoStamps).expect("saves");
        b.iter(|| compose(&today, &save, &NoStamps).expect("composes"))
    });
    group.finish();
}

criterion_group!(benches, on_the_frame, off_the_frame, over_an_edited_level);
