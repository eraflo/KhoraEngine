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

//! Criterion benchmarks of a scene as a file: taken from the world, written,
//! read, and two versions of it merged.

use criterion::{criterion_group, Criterion};
use khora_data::scene::{
    capture_world, merge_scenes, read_scene_file, write_scene_file, CompactEncoding, SceneEncoding,
    TextEncoding,
};
use std::hint::black_box;

use super::scene_load::scene;

/// Taking, writing and reading a scene of 10 000 entities.
fn files(c: &mut Criterion) {
    let record = || capture_world(&scene()).expect("captures");
    let mut group = c.benchmark_group("Scene file, 10k entities");
    group.sample_size(20);
    group.bench_function("captured", |b| {
        let world = scene();
        b.iter_with_large_drop(|| capture_world(&world).expect("captures"));
    });
    let encodings: [(&str, &dyn SceneEncoding); 2] =
        [("text", &TextEncoding), ("compact", &CompactEncoding)];
    for (name, encoding) in encodings {
        group.bench_function(format!("{name} written"), |b| {
            let record = record();
            b.iter(|| black_box(write_scene_file(&record, encoding).expect("writes")));
        });
        group.bench_function(format!("{name} read"), |b| {
            let file = write_scene_file(&record(), encoding).expect("writes");
            b.iter_with_large_drop(|| read_scene_file(&file).expect("reads"));
        });
    }
    group.finish();
}

/// Merging two versions of a scene, one of which lost an entity.
fn merging(c: &mut Criterion) {
    let mut group = c.benchmark_group("Scene merged, 10k entities");
    group.sample_size(10);
    group.bench_function("one side edited", |b| {
        let base = capture_world(&scene()).expect("captures");
        let mut ours = base.clone();
        ours.entities.pop();
        b.iter(|| black_box(merge_scenes(&base, &ours, &base).expect("merges")));
    });
    group.finish();
}

criterion_group!(benches, files, merging);
