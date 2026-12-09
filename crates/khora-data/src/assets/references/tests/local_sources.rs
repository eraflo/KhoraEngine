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

//! The local sources a value carries, built into a store as its references are listed.

use khora_core::asset::{InlineMaterial, StandardMaterial};
use khora_core::math::LinearRgba;

use super::*;
use crate::assets::{Arrival, ArrivalKind, ArrivalsRead, AssetStore};

/// The reader these tests follow a store's materials as.
const READER: &str = "local_source_tests";

/// A material reference carrying an inline material of colour `red`.
fn inline(red: f32) -> AssetRef<Box<dyn Material>> {
    AssetRef::Local(InlineMaterial::new(Box::new(StandardMaterial {
        base_color: LinearRgba::new(red, 0.4, 0.6, 1.0),
        ..Default::default()
    })))
}

/// The arrivals of `store`'s materials since the last call; none on the first.
fn arrived(store: &AssetStore) -> Vec<Arrival> {
    match store
        .store::<Box<dyn Material>>()
        .read()
        .expect("the store's lock")
        .arrivals(READER)
    {
        ArrivalsRead::Since(arrivals) => arrivals,
        ArrivalsRead::Resync => Vec::new(),
    }
}

/// Two equal inline materials are built into the store once, under the uuid
/// of their content; listed again, the store holds it and nothing lands.
#[test]
fn a_local_source_is_published_once_by_its_content() {
    let pair = vec![inline(0.2), inline(0.2)];
    let uuid = pair[0].uuid();
    assert_eq!(uuid, pair[1].uuid(), "the premise: one content, one uuid");
    let store = AssetStore::new();
    let _ = arrived(&store);

    let mut out = Vec::new();
    pair.references_building(&store, &mut out);
    assert_eq!(
        out,
        vec![local(uuid, kinds::MATERIAL); 2],
        "each reference is listed, as a local source"
    );
    assert!(
        store
            .store::<Box<dyn Material>>()
            .read()
            .expect("the store's lock")
            .contains(&uuid),
        "the material is built under the uuid of its content"
    );
    assert_eq!(
        arrived(&store),
        vec![Arrival {
            uuid,
            kind: ArrivalKind::Landed,
        }],
        "one copy lands for the two references"
    );

    let mut again = Vec::new();
    pair.references_building(&store, &mut again);
    assert_eq!(again, out, "listed again, the same references");
    assert!(
        arrived(&store).is_empty(),
        "a source the store holds is not built again"
    );
}
