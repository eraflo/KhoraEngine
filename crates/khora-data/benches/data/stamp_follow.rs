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

//! What a frame pays when a stamp of 1 000 imprints is edited: the commit of
//! the follow alone, its files being read and compared off the frame.

use std::hint::black_box;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use criterion::{criterion_group, BatchSize, Criterion};
use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::{
    capture_subtree, lay_stamp, LaidStamps, PreparedFollow, SceneRecord, StampRevisions,
    StampSource,
};

const IMPRINTS: usize = 1_000;
const MEMBERS: usize = 10;

/// One stamp's file, rewritten in place.
struct OneFile(Mutex<SceneRecord>);

impl StampSource for OneFile {
    fn stamp(&self, _: AssetUUID) -> Result<SceneRecord, String> {
        self.0
            .lock()
            .map(|record| record.clone())
            .map_err(|error| error.to_string())
    }
}

/// A world holding the 1 000 imprints, laid and settled.
struct Laid {
    world: World,
    stamp: AssetUUID,
    file: Arc<OneFile>,
    revisions: Arc<StampRevisions>,
    /// The stamp as edited, to be written.
    edited: SceneRecord,
}

/// Lays the imprints of a stamp that `edit` changes, `edit` being given its last member.
fn laid(edit: impl Fn(&mut World, EntityId)) -> Laid {
    let mut stage = World::new();
    let root = stage.spawn((Transform::default(), Name::new("Root")));
    let mut last = root;
    for i in 1..MEMBERS {
        last = stage.spawn((
            Transform::from_translation(Vec3::new(i as f32, 0.0, 0.0)),
            Name::new(format!("Member {i}")),
        ));
        stage.set_parent(last, Some(root));
    }
    let file = Arc::new(OneFile(Mutex::new(
        capture_subtree(&stage, root).expect("captures"),
    )));
    edit(&mut stage, last);
    let edited = capture_subtree(&stage, root).expect("captures");

    let revisions = Arc::new(StampRevisions::new());
    let stamps = LaidStamps {
        source: file.clone(),
        revisions: Arc::clone(&revisions),
    };
    let (mut world, stamp) = (World::new(), AssetUUID::new());
    for _ in 0..super::sized(IMPRINTS) {
        lay_stamp(&mut world, stamp, &stamps).expect("laid");
    }
    Laid {
        world,
        stamp,
        file,
        revisions,
        edited,
    }
}

impl Laid {
    /// Writes the other version of the stamp, and prepares its follow.
    fn swap(&mut self) -> PreparedFollow {
        let mut file = self.file.0.lock().expect("the file");
        std::mem::swap(&mut *file, &mut self.edited);
        drop(file);
        self.revisions.note_changed([self.stamp]);
        self.revisions
            .file_follow(&self.world, self.file.clone())
            .expect("filed")
            .prepare()
    }
}

fn bench_stamp_follow(c: &mut Criterion) {
    let mut group = c.benchmark_group("Stamp edited, 1k imprints of 10");
    group.sample_size(20);
    let value = |world: &mut World, member| {
        world.get_mut::<Transform>(member).expect("placed").scale = Vec3::new(2.0, 2.0, 2.0);
    };
    let gained = |world: &mut World, member| {
        let made = world.spawn((Transform::default(), Name::new("Gained")));
        world.set_parent(made, Some(member));
    };
    let mut bench = |name: &str, laid: &dyn Fn() -> Laid| {
        group.bench_function(format!("{name}: prepare, off the frame"), |b| {
            let mut laid = laid();
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let start = Instant::now();
                    let follow = laid.swap();
                    spent += start.elapsed();
                    // Followed, for the next version to be another than the one laid.
                    black_box(follow.commit(&mut laid.world));
                }
                spent
            });
        });
        group.bench_function(format!("{name}: commit, on the frame"), |b| {
            // The two versions in turn: each commit brings the imprints to the other.
            let laid = std::cell::RefCell::new(laid());
            b.iter_batched(
                || laid.borrow_mut().swap(),
                |follow| {
                    let outcome = follow.commit(&mut laid.borrow_mut().world);
                    assert_eq!(outcome.followed.len(), 1, "followed");
                },
                BatchSize::PerIteration,
            );
        });
    };
    bench("one value", &|| laid(value));
    bench("a member gained or lost", &|| laid(gained));
    group.finish();
}

criterion_group!(benches, bench_stamp_follow);
