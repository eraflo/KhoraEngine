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

//! What a world and a scene record hold in memory, measured by criterion in
//! bytes. Apart from the other benches: it counts through a global allocator,
//! which would slow the times they take.

use criterion::measurement::{Measurement, ValueFormatter};
use criterion::{Criterion, Throughput};
use khora_core::math::Vec3;
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::capture_world;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The bytes allocated and not yet freed.
static LIVE: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static COUNTING: Counting = Counting;

/// The system's allocator, counting what is live.
struct Counting;

// SAFETY: every call goes to `System` unchanged, which upholds the contract.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's own guarantees on `layout`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's own guarantees on `at` and `layout`.
        unsafe { System.dealloc(at, layout) }
    }
}

/// Bytes, in place of a time.
struct Bytes;

impl Measurement for Bytes {
    type Intermediate = usize;
    type Value = usize;

    fn start(&self) -> usize {
        LIVE.load(Ordering::Relaxed)
    }

    fn end(&self, before: usize) -> usize {
        LIVE.load(Ordering::Relaxed).saturating_sub(before)
    }

    fn add(&self, one: &usize, other: &usize) -> usize {
        one + other
    }

    fn zero(&self) -> usize {
        0
    }

    fn to_f64(&self, value: &usize) -> f64 {
        *value as f64
    }

    fn formatter(&self) -> &dyn ValueFormatter {
        self
    }
}

impl ValueFormatter for Bytes {
    fn scale_values(&self, _: f64, values: &mut [f64]) -> &'static str {
        for value in values {
            *value /= 1024.0;
        }
        "KiB"
    }

    fn scale_throughputs(&self, _: f64, _: &Throughput, values: &mut [f64]) -> &'static str {
        self.scale_values(0.0, values)
    }

    fn scale_for_machines(&self, _: &mut [f64]) -> &'static str {
        "B"
    }
}

/// Returns a world of 10 000 entities, each placed and named.
fn world() -> World {
    let mut world = World::new();
    for i in 0..10_000 {
        let place = Transform::from_translation(Vec3::new(i as f32, 0.0, 0.0));
        world.spawn((place, Name::new(format!("Entity {i}"))));
    }
    world
}

/// Measures what `make`'s value holds, under `name`.
fn held<T>(c: &mut Criterion<Bytes>, name: &str, make: impl Fn() -> T) {
    c.bench_function(name, |b| {
        b.iter_custom(|runs| {
            let mut bytes = 0;
            for _ in 0..runs {
                let before = LIVE.load(Ordering::Relaxed);
                let kept = make();
                bytes += LIVE.load(Ordering::Relaxed).saturating_sub(before);
                drop(kept);
            }
            bytes
        });
    });
}

fn main() {
    let mut c = Criterion::default()
        .with_measurement(Bytes)
        .sample_size(10)
        .without_plots()
        .configure_from_args();
    held(&mut c, "Memory, 10k entities/world", world);
    let scene = world();
    held(&mut c, "Memory, 10k entities/record", || {
        capture_world(&scene).expect("captures")
    });
    c.final_summary();
}
