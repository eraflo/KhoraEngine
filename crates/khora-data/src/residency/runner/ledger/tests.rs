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

//! Tests of the ledger: the uses each dependency's copy has among a residency's copies.

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::renderer::api::gpu_scene::GpuMesh;
use khora_core::renderer::api::pipeline::PrimitiveTopology;
use khora_core::renderer::api::resource::{BufferId, IndexFormat};

use super::{MadeWith, ResidencyLedger, Superseded};
use crate::residency::MeshOnGpu;

/// A copy standing for any device copy: what it holds is never read.
fn a_copy() -> AssetHandle<GpuMesh> {
    AssetHandle::new(GpuMesh {
        vertex_buffer: BufferId(0),
        index_buffer: BufferId(0),
        index_count: 0,
        index_format: IndexFormat::Uint32,
        primitive_topology: PrimitiveTopology::TriangleList,
    })
}

/// **The uses of a dependency's copy follow every copy made, in flight or superseded with it.**
///
/// A use is counted per copy recorded made with it, filed in flight with it,
/// or kept superseded with it; it leaves when that copy is recorded made
/// with another, waits, is taken out of flight, is forgotten or is released.
/// The ledger says a copy was made with it while one use is left.
#[test]
fn uses_count_made_in_flight_and_superseded() {
    let ledger = ResidencyLedger::<MeshOnGpu>::default();
    let (first, second, texture) = (AssetUUID::new(), AssetUUID::new(), AssetUUID::new());
    let uses = |generation| ledger.lineage.uses(texture, generation);

    ledger.record_made(first, 1, vec![(texture, 3)]);
    ledger.record_made(second, 1, vec![(texture, 3)]);
    assert_eq!(uses(3), 2, "two copies recorded made with it");
    assert!(ledger.made_with(texture, 3));

    ledger.record_made(first, 2, vec![(texture, 4)]);
    assert_eq!(
        (uses(3), uses(4)),
        (1, 1),
        "a copy recorded made again leaves the use of what it was made with"
    );

    ledger.record_waiting(second, vec![texture]);
    assert_eq!(uses(3), 0, "a waiting copy was made with nothing");
    assert!(!ledger.made_with(texture, 3), "no use is left");

    ledger.file_in_flight(second, 2, vec![(texture, 4)]);
    assert_eq!(uses(4), 2, "a copy in flight uses what it is made on");
    ledger.file_in_flight(second, 3, vec![(texture, 5)]);
    assert_eq!(
        (uses(4), uses(5)),
        (1, 1),
        "filed again, its earlier filing leaves"
    );
    assert_eq!(
        ledger.take_in_flight(&second),
        Some((3, vec![(texture, 5)])),
        "the entry filed last is taken"
    );
    assert_eq!(uses(5), 0, "taken out of flight, it uses nothing");
    assert_eq!(ledger.take_in_flight(&second), None, "taken once");

    ledger.supersede(Superseded {
        uuid: first,
        generation: 7,
        copy: a_copy(),
        with: vec![(texture, 4)],
    });
    assert_eq!(
        uses(4),
        2,
        "the superseded copy and the copy recorded made both use it"
    );

    ledger.forget(&first);
    assert_eq!(uses(4), 1, "forgotten, the record leaves its use");
    assert!(
        ledger.made_with(texture, 4),
        "the superseded copy still uses it"
    );

    assert!(
        ledger.release_superseded(first, 7).is_some(),
        "the superseded copy is taken out to be released"
    );
    assert_eq!(uses(4), 0, "released, it uses nothing");
    assert!(!ledger.made_with(texture, 4), "no use is left");
    assert!(
        ledger.release_superseded(first, 7).is_none(),
        "released once"
    );
}

/// **The uses count always equals a recount from the copies themselves.**
///
/// After each operation that records a copy made, waiting, filed in flight,
/// taken out of flight, superseded, forgotten or released, the count kept
/// step by step equals the uses recounted from the records made, the
/// filings in flight and the superseded copies.
#[test]
fn the_uses_count_agrees_with_a_recount() {
    let ledger = ResidencyLedger::<MeshOnGpu>::default();
    let [first, second, third] = [(); 3].map(|()| AssetUUID::new());
    let [oak, elm] = [(); 2].map(|()| AssetUUID::new());
    let agrees = |step: &str| {
        assert_eq!(
            ledger.lineage.counted_uses(),
            ledger.recounted_uses(),
            "after {step}, the uses count drifted from its recount"
        );
    };

    ledger.record_made(first, 1, vec![(oak, 1), (elm, 1)]);
    agrees("a copy recorded made with two dependencies");
    ledger.record_made(second, 1, vec![(oak, 1)]);
    agrees("a second copy recorded made with one of them");
    ledger.record_made(first, 2, vec![(oak, 2)]);
    agrees("a copy recorded made again with another generation");
    ledger.file_in_flight(third, 1, vec![(oak, 2), (elm, 1)]);
    agrees("a copy filed in flight");
    ledger.file_in_flight(third, 2, vec![(elm, 2)]);
    agrees("a copy filed in flight again");
    let earlier: MadeWith = vec![(oak, 2), (elm, 1)];
    assert!(
        !ledger.take_in_flight_if(&third, 1, &earlier),
        "the premise: an earlier filing is not taken"
    );
    agrees("an earlier filing refused");
    let last: MadeWith = vec![(elm, 2)];
    assert!(ledger.take_in_flight_if(&third, 2, &last));
    agrees("the filing taken out of flight");
    ledger.supersede(Superseded {
        uuid: second,
        generation: 1,
        copy: a_copy(),
        with: vec![(oak, 1)],
    });
    agrees("a copy superseded");
    ledger.record_waiting(second, vec![oak]);
    agrees("a copy waiting");
    ledger.file_in_flight(second, 3, vec![(oak, 2)]);
    agrees("a waiting copy filed in flight");
    assert!(ledger.take_in_flight(&second).is_some());
    agrees("a filing taken");
    ledger.forget_copy(&first);
    agrees("a copy's record forgotten, its links kept");
    ledger.record_made(first, 3, vec![(oak, 2), (oak, 2)]);
    agrees("a copy made with one dependency named twice");
    ledger.forget(&first);
    agrees("a copy forgotten");
    assert!(ledger.release_superseded(second, 1).is_some());
    agrees("the superseded copy released");
    assert!(
        ledger.recounted_uses().is_empty(),
        "every copy gone, nothing is used"
    );
}
