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

//! Reclaiming a target's room: what no copy may stand on once it is given back.
//!
//! `Tile` copies what something names onto a `Room`: pages of a few places
//! each, a fresh page started whenever the runner reclaims.

use super::*;

khora_core::register_asset_kind!(
    /// A test-only kind: a value packed into a room's page.
    const TILE = "residency_runner_tile"
);

/// A tile: its label.
#[derive(Debug)]
struct TileSource {
    label: &'static str,
}

impl Stored for TileSource {}

impl Asset for TileSource {
    const KIND: AssetKind = TILE;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

inventory::submit!(AssetValueRegistration::of::<TileSource>());

/// The device copy of a tile: the page it stands on.
#[derive(Debug)]
struct TileCopy {
    page: u64,
}

impl Stored for TileCopy {}

/// A pool of pages, each with `places` places, filled in order.
#[derive(Debug)]
struct Room {
    places: usize,
    /// The page tiles are packed into, and how many places it has used.
    current: Mutex<(u64, usize)>,
}

impl Room {
    fn with_places(places: usize) -> Self {
        Self {
            places,
            current: Mutex::new((0, 0)),
        }
    }

    /// Returns the page tiles are packed into.
    fn page(&self) -> u64 {
        self.current.lock_recovered().0
    }
}

/// A tile packed into the room's current page.
struct Tile;

impl Residency for Tile {
    const NAME: &'static str = "residency_runner_tile";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = TileSource;
    type Resident = TileCopy;
    type Form = ();
    type Target<'a> = &'a Room;

    fn target(runtime: &Runtime) -> Option<&Room> {
        runtime.resources.get::<Room>()
    }

    fn make(source: &TileSource, _form: (), room: &mut &Room) -> Result<TileCopy, ResidencyError> {
        let mut current = room.current.lock_recovered();
        if current.1 == room.places {
            return Err(ResidencyError::no_room(
                Self::NAME,
                format!("no place left for `{}`", source.label),
            ));
        }
        current.1 += 1;
        Ok(TileCopy { page: current.0 })
    }

    fn release(_copy: &TileCopy, _room: &mut &Room) {}

    fn reclaim(room: &mut &Room) -> bool {
        let mut current = room.current.lock_recovered();
        *current = (current.0 + 1, 0);
        true
    }
}

crate::register_residency!(Tile, wanted = Named);

/// A resource naming tiles.
#[derive(serde::Serialize)]
struct Mosaic(Vec<AssetRef<TileSource>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Mosaic>("ResidencyRunnerMosaic")
}

/// Lands a tile labelled `label` under `uuid`.
fn land_tile(rig: &Rig, uuid: AssetUUID, label: &'static str) {
    rig.store
        .store::<TileSource>()
        .write()
        .expect("the tile store")
        .insert(uuid, AssetHandle::new(TileSource { label }));
}

/// The page of every tile copy the store holds.
fn pages(rig: &Rig) -> Vec<(AssetUUID, u64)> {
    let copies = rig.store.store::<TileCopy>();
    let copies = copies.read().expect("the tile copies");
    copies
        .keys()
        .filter_map(|uuid| copies.get(&uuid).map(|copy| (uuid, copy.page)))
        .collect()
}

/// **After a reclaim, no copy stands on the room given back.**
///
/// Two tiles fill a page of two places; a third lands and finds no room. The
/// runner reclaims: a fresh page is started and every copy is made again on
/// it. A copy that does not fit even there is not left in the store on the
/// page given back.
#[test]
fn after_a_reclaim_no_copy_stands_on_the_room_given_back() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(Room::with_places(2));
    let [first, second, third] =
        ["tiles/first", "tiles/second", "tiles/third"].map(AssetUUID::new_v5);
    rig.runtime
        .resources
        .insert(Mosaic([first, second, third].map(AssetRef::Asset).to_vec()));
    land_tile(&rig, first, "first");
    land_tile(&rig, second, "second");
    rig.run(Tile::NAME);
    assert_eq!(pages(&rig).len(), 2, "the premise: two tiles fill the page");

    land_tile(&rig, third, "third");
    rig.run(Tile::NAME);

    let page = rig
        .runtime
        .resources
        .get::<Room>()
        .expect("the rig holds a room")
        .page();
    assert_eq!(page, 1, "the premise: the runner reclaimed once");
    let stale: Vec<(AssetUUID, u64)> = pages(&rig)
        .into_iter()
        .filter(|(_, on)| *on != page)
        .collect();
    assert!(
        stale.is_empty(),
        "every copy the store holds stands on the current page: {stale:?}"
    );
}
