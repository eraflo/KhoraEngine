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

use super::{ResidencyLedger, Superseded};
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
