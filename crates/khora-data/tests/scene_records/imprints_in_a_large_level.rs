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

//! What an imprint costs to save does not depend on the scene around it.

use std::time::{Duration, Instant};

use khora_core::asset::AssetUUID;
use khora_data::ecs::Name;
use khora_data::scene::{capture_subtree, collapse, lay_stamp};

use super::stamp_sample::Library;
use super::*;

/// How long a scene of `imprints` one-entity imprints among `others` entities
/// takes to be written as links to its stamp: the best of three.
fn collapsing(imprints: usize, others: usize) -> Duration {
    let mut source = World::new();
    let arrow = source.spawn(Name::new("Arrow"));
    source.mark_authored(arrow).expect("authored");
    let stamp = AssetUUID::new();
    let library =
        Library::default().with(stamp, capture_subtree(&source, arrow).expect("captures"));

    let mut world = World::new();
    for _ in 0..imprints {
        lay_stamp(&mut world, stamp, &library).expect("the stamp is laid");
    }
    for _ in 0..others {
        world.spawn(Name::new("Stone"));
    }
    let scene = capture_world(&world).expect("captures");
    (0..3)
        .map(|_| {
            let start = Instant::now();
            let written = collapse(&scene, &library).expect("collapses");
            let spent = start.elapsed();
            assert_eq!(written.imprints.len(), imprints);
            spent
        })
        .min()
        .expect("three runs")
}

/// Imprints among other entities cost what each costs alone: an imprint's
/// merge reads its own entities, not every entity of the scene around it.
#[test]
fn an_imprint_costs_no_more_to_save_among_many_other_entities() {
    let alone = collapsing(400, 0) + collapsing(0, 8_000);
    let together = collapsing(400, 8_000);
    let ratio = together.as_secs_f64() / alone.as_secs_f64().max(1e-6);
    assert!(
        ratio < 3.0,
        "400 imprints among 8,000 entities cost {ratio:.1}x the two apart \
         ({together:?} against {alone:?})"
    );
}
