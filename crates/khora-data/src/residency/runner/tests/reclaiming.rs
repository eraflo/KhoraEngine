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
//! each, a fresh page started whenever the runner reclaims. `Card` does the
//! same on a `Binder`, and carries its copies onto the fresh page. An evicted
//! copy is taken off as the run takes one off: its make out lands nothing, and
//! no copy stays bound to it.

use super::off_the_frame::{Kiln, Shelf, Workshop};
use super::*;
use crate::assets::LivenessConfig;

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

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<TileSource>(
    "residency_runner_reclaiming_tests",
    crate::residency::Wanted::Named
));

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

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        source: &TileSource,
        _form: (),
        room: &mut &Room,
    ) -> Result<TileCopy, ResidencyError> {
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

khora_core::register_asset_kind!(
    /// A test-only kind: a value packed into a binder's page, and carried to the next.
    const CARD = "residency_runner_card"
);

/// A card: its label.
#[derive(Debug)]
struct CardSource {
    label: &'static str,
}

impl Stored for CardSource {}

impl Asset for CardSource {
    const KIND: AssetKind = CARD;
    type LocalSource = NoLocalSource;

    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}

inventory::submit!(AssetValueRegistration::of::<CardSource>());

// Read on the CPU by these tests: the maintenance never sheds their bytes.
inventory::submit!(crate::assets::CpuReaderRegistration::of::<CardSource>(
    "residency_runner_reclaiming_tests",
    crate::residency::Wanted::Named
));

/// The device copy of a card: the page it stands on, and the label of the source it was made from.
#[derive(Debug)]
struct CardCopy {
    page: u64,
    label: &'static str,
}

impl Stored for CardCopy {}

/// Pages of `places` places each, filled in order, logging every card made and carried.
#[derive(Debug)]
struct Binder {
    places: usize,
    /// The page cards are packed into, and how many places it has used.
    current: Mutex<(u64, usize)>,
    made: Mutex<Vec<&'static str>>,
    carried: Mutex<Vec<&'static str>>,
}

impl Binder {
    fn with_places(places: usize) -> Self {
        Self {
            places,
            current: Mutex::new((0, 0)),
            made: Mutex::new(Vec::new()),
            carried: Mutex::new(Vec::new()),
        }
    }

    /// Returns the page cards are packed into.
    fn page(&self) -> u64 {
        self.current.lock_recovered().0
    }

    /// Takes a place on the current page; returns that page, or `None` when it is full.
    fn place(&self) -> Option<u64> {
        let mut current = self.current.lock_recovered();
        if current.1 == self.places {
            return None;
        }
        current.1 += 1;
        Some(current.0)
    }

    /// Returns the label of every card made from its source, in order.
    fn made(&self) -> Vec<&'static str> {
        self.made.lock_recovered().clone()
    }

    /// Returns the label of every card carried to a fresh page, in order.
    fn carried(&self) -> Vec<&'static str> {
        self.carried.lock_recovered().clone()
    }
}

/// A card packed into the binder's current page, carried onto a fresh one.
struct Card;

impl Residency for Card {
    const NAME: &'static str = "residency_runner_card";
    const DEVICE: DeviceClass = DeviceClass::Other;
    type Source = CardSource;
    type Resident = CardCopy;
    type Form = ();
    type Target<'a> = &'a Binder;

    fn target(runtime: &Runtime) -> Option<&Binder> {
        runtime.resources.get::<Binder>()
    }

    fn make(
        _uuid: khora_core::asset::AssetUUID,
        source: &CardSource,
        _form: (),
        binder: &mut &Binder,
    ) -> Result<CardCopy, ResidencyError> {
        let page = binder.place().ok_or_else(|| {
            ResidencyError::no_room(Self::NAME, format!("no place left for `{}`", source.label))
        })?;
        binder.made.lock_recovered().push(source.label);
        Ok(CardCopy {
            page,
            label: source.label,
        })
    }

    fn release(_copy: &CardCopy, _binder: &mut &Binder) {}

    fn reclaim(binder: &mut &Binder) -> bool {
        let mut current = binder.current.lock_recovered();
        *current = (current.0 + 1, 0);
        true
    }

    fn carry(copy: &CardCopy, binder: &mut &Binder) -> Option<Result<CardCopy, ResidencyError>> {
        let Some(page) = binder.place() else {
            return Some(Err(ResidencyError::no_room(
                Self::NAME,
                format!("no place left to carry `{}`", copy.label),
            )));
        };
        binder.carried.lock_recovered().push(copy.label);
        Some(Ok(CardCopy {
            page,
            label: copy.label,
        }))
    }
}

crate::register_residency!(Card, wanted = Named);

/// A resource naming cards.
#[derive(serde::Serialize)]
struct Binding(Vec<AssetRef<CardSource>>);

inventory::submit! {
    AssetReferenceRegistration::resource::<Binding>("ResidencyRunnerBinding")
}

/// Lands a card labelled `label` under `uuid`.
fn land_card(rig: &Rig, uuid: AssetUUID, label: &'static str) {
    rig.store
        .store::<CardSource>()
        .write()
        .expect("the card store")
        .insert(uuid, AssetHandle::new(CardSource { label }));
}

/// The binder of the rig.
fn binder(rig: &Rig) -> &Binder {
    rig.runtime
        .resources
        .get::<Binder>()
        .expect("the rig holds a binder")
}

/// The page and label of the copy the store holds for the card `uuid`.
fn card_copy(rig: &Rig, uuid: AssetUUID) -> Option<(u64, &'static str)> {
    rig.store
        .store::<CardCopy>()
        .read()
        .expect("the card copies")
        .get(&uuid)
        .map(|copy| (copy.page, copy.label))
}

/// **A carried copy keeps its generation: it is not made again for the same source.**
///
/// Three cards fill a page of three places; the first is then named no
/// more, and a fourth lands and finds no room. The runner reclaims: it
/// carries the two cards still named onto the fresh page, in the order they
/// were made, retires the first and makes the fourth. Later runs, a resync of
/// the cards' arrivals among them, make none of the carried cards again.
#[test]
fn a_carried_copy_keeps_its_generation() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(Binder::with_places(3));
    let [first, second, third, fourth, busy] = [
        "cards/first",
        "cards/second",
        "cards/third",
        "cards/fourth",
        "cards/busy",
    ]
    .map(AssetUUID::new_v5);
    rig.runtime.resources.insert(Binding(
        [first, second, third].map(AssetRef::Asset).to_vec(),
    ));
    for (uuid, label) in [(first, "first"), (second, "second"), (third, "third")] {
        land_card(&rig, uuid, label);
        rig.run(Card::NAME);
    }
    assert_eq!(
        binder(&rig).made(),
        ["first", "second", "third"],
        "the premise: three cards fill the page"
    );

    rig.runtime.resources.insert(Binding(
        [second, third, fourth].map(AssetRef::Asset).to_vec(),
    ));
    land_card(&rig, fourth, "fourth");
    rig.run(Card::NAME);

    assert_eq!(
        binder(&rig).page(),
        1,
        "the premise: the runner reclaimed once"
    );
    assert_eq!(
        binder(&rig).carried(),
        ["second", "third"],
        "the cards still named are carried, in the order they were made"
    );
    assert_eq!(
        binder(&rig).made(),
        ["first", "second", "third", "fourth"],
        "a carried card is not made again; the refused one is made after them"
    );
    assert_eq!(
        card_copy(&rig, first),
        None,
        "a card named no more is retired"
    );
    for (uuid, label) in [(second, "second"), (third, "third"), (fourth, "fourth")] {
        assert_eq!(
            card_copy(&rig, uuid),
            Some((1, label)),
            "`{label}` stands on the fresh page"
        );
    }

    for _ in 0..=ARRIVALS_KEPT {
        land_card(&rig, busy, "busy");
    }
    for _ in 0..3 {
        rig.run(Card::NAME);
    }
    assert_eq!(
        binder(&rig).made(),
        ["first", "second", "third", "fourth"],
        "the carried cards stay current across later runs and a resync"
    );
    assert_eq!(binder(&rig).carried(), ["second", "third"], "carried once");
}

/// Returns every branch copy the store holds that was made on a leaf copy the store does not hold.
fn branches_bound_to_a_leaf_gone(rig: &Rig) -> Vec<AssetUUID> {
    let leaves = rig.store.store::<LeafCopy>();
    let leaves = leaves.read().expect("the leaf copies");
    let branches: Vec<AssetUUID> = rig
        .store
        .store::<BranchCopy>()
        .read()
        .expect("the branch copies")
        .keys()
        .collect();
    let ledger = rig.branch_ledger();
    let made = ledger.lineage.made.lock_recovered();
    branches
        .into_iter()
        .filter(|branch| {
            made.with_of(branch).is_some_and(|with| {
                with.iter()
                    .any(|(leaf, generation)| leaves.generation(leaf) != Some(*generation))
            })
        })
        .collect()
}

/// **A copy evicted while it is made again does not land back.**
///
/// The clay's copy is held, and its source replaced: the run files the new
/// copy. While it is made off the frame, nothing names the clay any more and
/// the maintenance evicts the copy held. The new copy reaches the boundary: it
/// is not stored, and is released at the next maintenance.
#[test]
fn a_copy_evicted_while_remade_does_not_land_back() {
    let oak = AssetUUID::new_v5("clay/evicted");
    let mut shop = Workshop::new(&[oak]);
    shop.land(oak, "oak v1");
    shop.run(Kiln::NAME);
    shop.fire_filed();
    assert_eq!(
        shop.copy(oak).map(|copy| copy.label),
        Some("oak v1"),
        "the premise: the first copy landed"
    );

    shop.land(oak, "oak v2");
    shop.run(Kiln::NAME);
    let staging = shop.make(shop.filed());
    shop.runtime.resources.insert(Shelf(Vec::new()));
    shop.maintenance();
    assert_eq!(
        shop.copy(oak),
        None,
        "the premise: the copy held is evicted"
    );
    assert!(
        shop.released_made_of("oak v1"),
        "the premise: the evicted copy is released"
    );

    shop.receive(staging);
    shop.intake();
    assert_eq!(
        shop.copy(oak),
        None,
        "the copy made for a copy evicted does not land back in the store"
    );
    assert_eq!(
        shop.ledger().retired_count(),
        1,
        "it is retired at the boundary"
    );
    shop.maintenance();
    assert!(
        shop.released_made_of("oak v2"),
        "the copy made for a copy evicted is released at the next maintenance"
    );
    shop.run(Kiln::NAME);
    assert!(shop.filed().is_empty(), "nothing named is filed again");
}

/// **No copy stays bound to a copy the eviction released.**
///
/// Two branches are made on one leaf, a third on a leaf of its own. One
/// branch of the shared leaf is named no more, then all of them; each
/// maintenance frees one copy at most. After every maintenance and every
/// frame, each branch copy the store holds was made on a leaf copy the store
/// still holds, and each leaf copy released is one no branch copy held was
/// made on.
#[test]
fn an_evicted_copy_unbinds_its_dependents() {
    let mut rig = Rig::new();
    let [oak, elm, ash] = [
        "branches/bound/oak",
        "branches/bound/elm",
        "branches/bound/ash",
    ]
    .map(AssetUUID::new_v5);
    let [acorn, nut] = ["leaves/bound/acorn", "leaves/bound/nut"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_leaf(nut, "nut");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.land_branch(elm, "elm", &[acorn]);
    rig.land_branch(ash, "ash", &[nut]);
    rig.runtime
        .resources
        .insert(Grove([oak, elm, ash].map(AssetRef::Asset).to_vec()));
    rig.frames(3);
    let Some(acorn_copy) = rig.leaf_copy(acorn) else {
        panic!("the premise: the shared leaf is made");
    };
    for branch in [oak, elm, ash] {
        assert!(
            rig.branch_copy(branch).is_some(),
            "the premise: {branch:?} is made"
        );
    }

    rig.runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 1,
    });
    let mut eviction = AssetEviction::new();
    rig.runtime
        .resources
        .insert(Grove(vec![AssetRef::Asset(oak)]));
    for step in 0..4 {
        rig.maintenance_with(&mut eviction);
        assert_eq!(
            branches_bound_to_a_leaf_gone(&rig),
            Vec::<AssetUUID>::new(),
            "maintenance {step}: a branch is bound to a leaf copy released"
        );
        rig.frame();
    }
    assert_eq!(
        rig.leaf_copy(acorn),
        Some(acorn_copy),
        "the leaf a named branch is made on is kept"
    );
    assert!(rig.branch_copy(oak).is_some(), "the named branch is kept");

    rig.runtime.resources.remove::<Grove>();
    for step in 0..6 {
        rig.maintenance_with(&mut eviction);
        assert_eq!(
            branches_bound_to_a_leaf_gone(&rig),
            Vec::<AssetUUID>::new(),
            "maintenance {step} with nothing named: a branch is bound to a leaf copy released"
        );
    }
    for branch in [oak, elm, ash] {
        assert_eq!(rig.branch_copy(branch), None, "{branch:?} is evicted");
    }
    for leaf in [acorn, nut] {
        assert_eq!(rig.leaf_copy(leaf), None, "{leaf:?} is evicted");
    }
    assert!(
        rig.bench().released(Leaf::NAME).contains(&acorn_copy),
        "the shared leaf is released once no branch is made on it"
    );
}
