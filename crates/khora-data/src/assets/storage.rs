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

//! A generic, type-safe storage for loaded asset handles.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use khora_core::asset::{Asset, AssetHandle, AssetUUID, NamedAsset, Stored};
use khora_core::sync::LockExt;

use crate::assets::journal::Journal;
use crate::assets::{Arrival, ArrivalKind, ArrivalsRead, AssetChanges, ARRIVALS_KEPT};

/// The in-memory cache of loaded assets of type `A`, keyed by UUID.
///
/// One handle per UUID: every request for a cached asset gets a clone of it.
/// Each insert and removal is recorded as an [`Arrival`], which every
/// reader of [`arrivals`](Self::arrivals) reads once: whoever writes the
/// store tells its readers by writing it.
pub struct Assets<A: Stored> {
    storage: HashMap<AssetUUID, AssetHandle<A>>,
    /// The generation of each value held: the one [`insert`](Self::insert) gave it.
    generations: HashMap<AssetUUID, u64>,
    /// The generation the next insert gives; never given twice by this store.
    next_generation: u64,
    /// The values whose bytes were dropped, each with what it names: its
    /// generation is kept in `generations` until it is restored or removed.
    shed: HashMap<AssetUUID, Vec<NamedAsset>>,
    /// The arrivals not every reader has read; a leaf lock, so a reader
    /// holding the store's read lock can read them.
    journal: Mutex<Journal>,
}

impl<A: Stored> Default for Assets<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: Stored> Clone for Assets<A> {
    /// Copies the handles; the clone's journal is empty and has no reader.
    fn clone(&self) -> Self {
        let kept = self.journal.lock_recovered().kept();
        Self {
            storage: self.storage.clone(),
            generations: self.generations.clone(),
            next_generation: self.next_generation,
            shed: self.shed.clone(),
            journal: Mutex::new(Journal::new(kept)),
        }
    }
}

impl<A: Stored> Assets<A> {
    /// Creates a new, empty asset storage whose journal keeps [`ARRIVALS_KEPT`] entries.
    pub fn new() -> Self {
        Self::with_arrivals_kept(ARRIVALS_KEPT)
    }

    /// Creates an empty asset storage whose arrivals journal keeps at most `kept` entries.
    pub fn with_arrivals_kept(kept: usize) -> Self {
        Self {
            storage: HashMap::new(),
            generations: HashMap::new(),
            next_generation: 1,
            shed: HashMap::new(),
            journal: Mutex::new(Journal::new(kept)),
        }
    }

    /// Caches `handle` under `uuid`, replacing any handle already there.
    ///
    /// Recorded as [`ArrivalKind::Landed`] for a uuid not held, else
    /// [`ArrivalKind::Replaced`]. Another value gets a new
    /// [`generation`](Self::generation); the value already held, stored again,
    /// keeps its own. A value stored over a shed copy replaces it, under a new generation.
    pub fn insert(&mut self, uuid: AssetUUID, handle: AssetHandle<A>) {
        let was_shed = self.shed.remove(&uuid).is_some();
        if was_shed
            || self.storage.get(&uuid) != Some(&handle)
            || !self.generations.contains_key(&uuid)
        {
            self.generations.insert(uuid, self.next_generation);
            self.next_generation += 1;
        }
        let kind = match self.storage.insert(uuid, handle) {
            Some(_) => ArrivalKind::Replaced,
            None if was_shed => ArrivalKind::Replaced,
            None => ArrivalKind::Landed,
        };
        self.journal.lock_recovered().record(Arrival { uuid, kind });
    }

    /// Returns the handle cached under `uuid`, if any.
    pub fn get(&self, uuid: &AssetUUID) -> Option<&AssetHandle<A>> {
        self.storage.get(uuid)
    }

    /// Returns the generation of the value held under `uuid`, if any.
    ///
    /// Each insert of another value gives a new one, never given twice by
    /// this store: two values with one generation are the same value. A
    /// clone of the store goes on from where it was cloned, so generations
    /// are compared within one store only.
    pub fn generation(&self, uuid: &AssetUUID) -> Option<u64> {
        self.generations.get(uuid).copied()
    }

    /// Checks if an asset with the specified UUID exists in the storage.
    pub fn contains(&self, uuid: &AssetUUID) -> bool {
        self.storage.contains_key(uuid)
    }

    /// Drops the cached handle for `uuid`, returning it if present.
    ///
    /// Clones already handed out keep the old asset alive until they drop, so
    /// a reader in flight never sees a half-loaded replacement. A removal is
    /// recorded as [`ArrivalKind::Gone`], as is forgetting a shed copy;
    /// removing nothing records nothing.
    pub fn remove(&mut self, uuid: &AssetUUID) -> Option<AssetHandle<A>> {
        let removed = self.storage.remove(uuid);
        let was_shed = self.shed.remove(uuid).is_some();
        self.generations.remove(uuid);
        if removed.is_some() || was_shed {
            self.journal.lock_recovered().record(Arrival {
                uuid: *uuid,
                kind: ArrivalKind::Gone,
            });
        }
        removed
    }

    /// Returns an iterator over every cached UUID.
    pub fn keys(&self) -> impl Iterator<Item = AssetUUID> + '_ {
        self.storage.keys().copied()
    }

    /// Returns whether the copy under `uuid` is shed: its bytes dropped, its generation kept.
    pub fn is_shed(&self, uuid: &AssetUUID) -> bool {
        self.shed.contains_key(uuid)
    }

    /// Returns whether the store holds a value under `uuid`, or keeps it shed.
    pub fn knows(&self, uuid: &AssetUUID) -> bool {
        self.storage.contains_key(uuid) || self.shed.contains_key(uuid)
    }

    /// Returns an iterator over every UUID whose copy is shed.
    pub fn shed_keys(&self) -> impl Iterator<Item = AssetUUID> + '_ {
        self.shed.keys().copied()
    }

    /// Returns what the shed copy under `uuid` names, `None` when it is not shed.
    pub fn shed_dependencies(&self, uuid: &AssetUUID) -> Option<&[NamedAsset]> {
        self.shed.get(uuid).map(Vec::as_slice)
    }

    /// Puts `handle` back under the shed `uuid`, under the generation it kept; returns whether it was shed.
    ///
    /// Recorded as [`ArrivalKind::Restored`]. A uuid not shed is left as it is.
    pub fn restore(&mut self, uuid: AssetUUID, handle: AssetHandle<A>) -> bool {
        if self.shed.remove(&uuid).is_none() {
            return false;
        }
        self.storage.insert(uuid, handle);
        self.journal.lock_recovered().record(Arrival {
            uuid,
            kind: ArrivalKind::Restored,
        });
        true
    }

    /// Returns the number of cached assets.
    pub fn len(&self) -> usize {
        self.storage.len()
    }

    /// Returns `true` if no assets are cached.
    pub fn is_empty(&self) -> bool {
        self.storage.is_empty()
    }

    /// Reads the arrivals `reader` has not seen yet and moves its cursor to the latest one.
    ///
    /// A reader that is new, or some of whose unread arrivals were dropped
    /// past the journal's cap, gets [`ArrivalsRead::Resync`] and must read the whole store.
    pub fn arrivals(&self, reader: &'static str) -> ArrivalsRead {
        self.journal.lock_recovered().read(reader)
    }

    /// Reads what changed since `reader` last read, each touched uuid once, and moves its cursor.
    ///
    /// A touched uuid is listed in `arrived` with the copy held now, or in
    /// `gone`. A reader that must resync gets every stored copy as arrived.
    pub fn changes(&self, reader: &'static str) -> AssetChanges<A> {
        let (touched, resynced): (Vec<AssetUUID>, bool) = match self.arrivals(reader) {
            ArrivalsRead::Since(arrivals) => {
                let mut seen = HashSet::new();
                // A copy shed or restored keeps its value: nothing changed.
                let touched = arrivals
                    .into_iter()
                    .filter(|arrival| {
                        !matches!(arrival.kind, ArrivalKind::Shed | ArrivalKind::Restored)
                    })
                    .map(|arrival| arrival.uuid)
                    .filter(|uuid| seen.insert(*uuid))
                    .collect();
                (touched, false)
            }
            ArrivalsRead::Resync => (self.keys().collect(), true),
        };
        let mut changes = AssetChanges {
            arrived: Vec::new(),
            gone: Vec::new(),
            resynced,
        };
        for uuid in touched {
            match self.storage.get(&uuid) {
                Some(copy) => changes.arrived.push((uuid, copy.clone())),
                None => changes.gone.push(uuid),
            }
        }
        changes
    }

    /// Returns how many arrivals the store has recorded: it grows on every
    /// insert and every removal of a held copy.
    ///
    /// Read without a reader's cursor, so a flow reading the store can fold
    /// it into its cache key.
    pub fn writes(&self) -> u64 {
        self.journal.lock_recovered().recorded()
    }

    /// Returns the number of entries the arrivals journal holds.
    #[cfg(test)]
    fn arrivals_held(&self) -> usize {
        self.journal.lock_recovered().len()
    }
}

impl<A: Asset> Assets<A> {
    /// Drops the bytes of the value held under `uuid`, keeping its generation and what it names.
    ///
    /// Returns whether a value was shed. Recorded as [`ArrivalKind::Shed`]; it
    /// is put back by [`restore`](Self::restore).
    pub fn shed(&mut self, uuid: &AssetUUID) -> bool {
        let Some(value) = self.storage.remove(uuid) else {
            return false;
        };
        let mut names = Vec::new();
        value.dependencies(&mut names);
        self.shed.insert(*uuid, names);
        self.journal.lock_recovered().record(Arrival {
            uuid: *uuid,
            kind: ArrivalKind::Shed,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Arrival, ArrivalKind, SoundData, ARRIVALS_KEPT};

    /// Local newtype wrapper so the orphan rule lets us `impl Stored` for it.
    /// `Stored` is just a marker trait (`Send + Sync + 'static`).
    #[derive(Debug, PartialEq)]
    struct TestAsset(String);
    impl Stored for TestAsset {}

    khora_core::register_asset_kind!(
        /// A test-only kind: the values these tests store.
        const TEST_ASSET = "storage_test_asset"
    );

    impl Asset for TestAsset {
        const KIND: khora_core::asset::AssetKind = TEST_ASSET;
        type LocalSource = khora_core::asset::NoLocalSource;

        fn dependencies(&self, _out: &mut Vec<khora_core::asset::NamedAsset>) {}
    }

    const RESIDENCY: &str = "residency";
    const TEXT_LAYOUT: &str = "text_layout";

    fn copy(name: &str) -> AssetHandle<TestAsset> {
        AssetHandle::new(TestAsset(name.into()))
    }

    fn uuid(path: &str) -> AssetUUID {
        AssetUUID::new_v5(path)
    }

    fn landed(uuid: AssetUUID) -> Arrival {
        Arrival {
            uuid,
            kind: ArrivalKind::Landed,
        }
    }

    fn replaced(uuid: AssetUUID) -> Arrival {
        Arrival {
            uuid,
            kind: ArrivalKind::Replaced,
        }
    }

    fn gone(uuid: AssetUUID) -> Arrival {
        Arrival {
            uuid,
            kind: ArrivalKind::Gone,
        }
    }

    fn shed(uuid: AssetUUID) -> Arrival {
        Arrival {
            uuid,
            kind: ArrivalKind::Shed,
        }
    }

    fn restored(uuid: AssetUUID) -> Arrival {
        Arrival {
            uuid,
            kind: ArrivalKind::Restored,
        }
    }

    /// Returns a store of `kept` journal entries on which `readers` have each read once.
    fn store_read_by(kept: usize, readers: &[&'static str]) -> Assets<TestAsset> {
        let assets = Assets::<TestAsset>::with_arrivals_kept(kept);
        for reader in readers {
            assert_eq!(assets.arrivals(reader), ArrivalsRead::Resync);
        }
        assets
    }

    /// Asserts `assets` journal keeps [`ARRIVALS_KEPT`] unread entries for a reader, and no more.
    fn assert_keeps_arrivals_kept<A: Stored>(
        mut assets: Assets<A>,
        make: impl Fn() -> AssetHandle<A>,
    ) {
        assert_eq!(assets.arrivals(RESIDENCY), ArrivalsRead::Resync);
        for i in 0..ARRIVALS_KEPT {
            assets.insert(uuid(&format!("mesh-{i}")), make());
        }
        assert_eq!(assets.arrivals_held(), ARRIVALS_KEPT);
        match assets.arrivals(RESIDENCY) {
            ArrivalsRead::Since(read) => assert_eq!(read.len(), ARRIVALS_KEPT),
            ArrivalsRead::Resync => panic!("a reader {ARRIVALS_KEPT} behind must not resync"),
        }

        for i in 0..=ARRIVALS_KEPT {
            assets.insert(uuid(&format!("mesh-{i}")), make());
        }
        // Its only reader fell past the cap: no reader can read what is left.
        assert_eq!(assets.arrivals_held(), 0);
        assert_eq!(assets.arrivals(RESIDENCY), ArrivalsRead::Resync);
    }

    /// What `reader` reads of `assets` changes now: sorted `(uuid, copy)`
    /// arrivals, sorted gone uuids, and whether it resynced.
    ///
    /// Checks each arrived copy is the one the store holds now.
    fn changes_now(
        assets: &Assets<TestAsset>,
        reader: &'static str,
    ) -> (Vec<(AssetUUID, String)>, Vec<AssetUUID>, bool) {
        let AssetChanges {
            arrived,
            mut gone,
            resynced,
        } = assets.changes(reader);
        let mut arrived: Vec<(AssetUUID, String)> = arrived
            .into_iter()
            .map(|(id, handle)| {
                assert_eq!(
                    assets.get(&id),
                    Some(&handle),
                    "an arrived copy is the one the store holds"
                );
                let TestAsset(name) = &*handle;
                (id, name.clone())
            })
            .collect();
        arrived.sort();
        gone.sort();
        (arrived, gone, resynced)
    }

    /// Returns `(uuid(name), copy)` as [`changes_now`] lists an arrival.
    fn arrived(name: &str, copy: &str) -> (AssetUUID, String) {
        (uuid(name), copy.to_owned())
    }

    #[test]
    fn a_store_counts_its_writes() {
        let mut assets = Assets::<TestAsset>::new();
        assert_eq!(assets.writes(), 0, "a new store has recorded nothing");

        assets.insert(uuid("a"), copy("first"));
        assert_eq!(assets.writes(), 1, "an insert");
        assets.insert(uuid("a"), copy("second"));
        assert_eq!(assets.writes(), 2, "a replace");
        assets.remove(&uuid("a"));
        assert_eq!(assets.writes(), 3, "a removal");

        assets.remove(&uuid("a"));
        assets.remove(&uuid("never-held"));
        assert_eq!(assets.writes(), 3, "removing nothing writes nothing");
    }

    #[test]
    fn a_store_counts_its_writes_past_what_its_readers_dropped() {
        const KEPT: usize = 2;
        let mut assets = store_read_by(KEPT, &[RESIDENCY]);
        for i in 0..5 {
            assets.insert(uuid(&format!("mesh-{i}")), copy("copy"));
            assets.arrivals(RESIDENCY);
        }
        assert_eq!(
            assets.arrivals_held(),
            0,
            "the premise: every entry was read"
        );

        assert_eq!(assets.writes(), 5, "every write is counted, read or not");
    }

    #[test]
    fn a_readers_first_read_is_a_resync() {
        let mut assets = Assets::<TestAsset>::new();
        assert_eq!(assets.arrivals(RESIDENCY), ArrivalsRead::Resync);

        // A reader new to a store that already holds arrivals resyncs too.
        assets.insert(uuid("a"), copy("a"));
        assert_eq!(assets.arrivals(TEXT_LAYOUT), ArrivalsRead::Resync);
    }

    #[test]
    fn a_resync_leaves_the_cursor_at_the_latest_arrival() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));
        assert_eq!(assets.arrivals(TEXT_LAYOUT), ArrivalsRead::Resync);

        assert_eq!(assets.arrivals(TEXT_LAYOUT), ArrivalsRead::Since(vec![]));
    }

    #[test]
    fn a_copy_inserted_after_a_read_is_landed_on_the_next_read() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));

        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a"))])
        );
    }

    #[test]
    fn inserting_under_a_uuid_already_held_is_replaced() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("first"));
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a"))])
        );

        assets.insert(uuid("a"), copy("second"));
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![replaced(uuid("a"))])
        );
    }

    #[test]
    fn removing_a_held_copy_is_gone_and_removing_an_absent_one_records_nothing() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a"))])
        );

        assert!(assets.remove(&uuid("a")).is_some());
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![gone(uuid("a"))])
        );

        assert!(assets.remove(&uuid("a")).is_none());
        assert!(assets.remove(&uuid("never-held")).is_none());
        assert_eq!(assets.arrivals(RESIDENCY), ArrivalsRead::Since(vec![]));
    }

    #[test]
    fn a_copy_removed_then_inserted_again_is_landed() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("first"));
        assets.remove(&uuid("a"));
        assets.insert(uuid("a"), copy("second"));

        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a")), gone(uuid("a")), landed(uuid("a"))])
        );
    }

    #[test]
    fn each_reader_sees_each_arrival_once() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a"))])
        );

        assert_eq!(assets.arrivals(RESIDENCY), ArrivalsRead::Since(vec![]));
    }

    #[test]
    fn two_readers_read_independently() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY, TEXT_LAYOUT]);
        assets.insert(uuid("a"), copy("a"));
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a"))])
        );

        assets.insert(uuid("b"), copy("b"));
        assert_eq!(
            assets.arrivals(TEXT_LAYOUT),
            ArrivalsRead::Since(vec![landed(uuid("a")), landed(uuid("b"))])
        );
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("b"))])
        );
    }

    #[test]
    fn arrivals_come_in_the_order_they_happened() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));
        assets.insert(uuid("b"), copy("b"));
        assets.remove(&uuid("a"));
        assets.insert(uuid("b"), copy("b2"));
        assets.insert(uuid("c"), copy("c"));

        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![
                landed(uuid("a")),
                landed(uuid("b")),
                gone(uuid("a")),
                replaced(uuid("b")),
                landed(uuid("c")),
            ])
        );
    }

    #[test]
    fn entries_every_reader_has_read_are_dropped() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY, TEXT_LAYOUT]);
        assets.insert(uuid("a"), copy("a"));
        assets.insert(uuid("b"), copy("b"));
        assert_eq!(assets.arrivals_held(), 2);

        // One reader has read them: the other still needs them.
        assets.arrivals(RESIDENCY);
        assert_eq!(assets.arrivals_held(), 2);

        assets.insert(uuid("c"), copy("c"));
        assets.arrivals(TEXT_LAYOUT);
        // `a` and `b` are read by both; `c` is not read by the residency yet.
        assert_eq!(assets.arrivals_held(), 1);

        assets.arrivals(RESIDENCY);
        assert_eq!(assets.arrivals_held(), 0);
    }

    #[test]
    fn a_reader_past_the_cap_reads_resync_and_the_journal_stays_under_it() {
        const KEPT: usize = 3;
        let mut assets = store_read_by(KEPT, &[RESIDENCY, TEXT_LAYOUT]);
        for i in 0..5 {
            let path = format!("mesh-{i}");
            assets.insert(uuid(&path), copy(&path));
            assert!(assets.arrivals_held() <= KEPT);
            // The residency keeps up; the text layout does not read.
            assert_eq!(
                assets.arrivals(RESIDENCY),
                ArrivalsRead::Since(vec![landed(uuid(&path))])
            );
        }
        // The text layout fell behind and the residency has read everything.
        assert_eq!(assets.arrivals_held(), 0);

        assert_eq!(assets.arrivals(TEXT_LAYOUT), ArrivalsRead::Resync);
        assert_eq!(assets.arrivals_held(), 0);

        // After the resync its cursor stands at the latest arrival.
        assets.insert(uuid("after"), copy("after"));
        assert_eq!(
            assets.arrivals(TEXT_LAYOUT),
            ArrivalsRead::Since(vec![landed(uuid("after"))])
        );
    }

    #[test]
    fn a_reader_exactly_the_cap_behind_reads_every_arrival() {
        const KEPT: usize = 3;
        let mut assets = store_read_by(KEPT, &[RESIDENCY]);
        let uuids: Vec<AssetUUID> = (0..KEPT).map(|i| uuid(&format!("mesh-{i}"))).collect();
        for (i, id) in uuids.iter().enumerate() {
            assets.insert(*id, copy(&format!("mesh-{i}")));
        }

        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(uuids.into_iter().map(landed).collect())
        );
    }

    #[test]
    fn a_new_store_keeps_arrivals_kept_entries() {
        assert_keeps_arrivals_kept(Assets::<TestAsset>::new(), || copy("mesh"));
    }

    #[test]
    fn a_default_store_keeps_arrivals_kept_entries() {
        assert_keeps_arrivals_kept(Assets::<SoundData>::default(), || {
            AssetHandle::new(SoundData::default())
        });
    }

    #[test]
    fn a_clones_journal_starts_empty_and_without_readers() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));

        let clone = assets.clone();
        assert!(clone.contains(&uuid("a")));
        assert_eq!(clone.arrivals_held(), 0);
        assert_eq!(clone.arrivals(RESIDENCY), ArrivalsRead::Resync);

        // The original's reader still has its arrival.
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(uuid("a"))])
        );
    }

    #[test]
    fn arrivals_recorded_while_no_reader_reads_are_not_held() {
        // A reader that comes later resyncs, so no one can ever read them.
        let mut assets = Assets::<TestAsset>::new();
        assets.insert(uuid("a"), copy("a"));
        assets.insert(uuid("a"), copy("a2"));
        assets.remove(&uuid("a"));

        assert_eq!(assets.arrivals_held(), 0);
    }

    #[test]
    fn a_reader_that_must_resync_does_not_hold_what_the_others_read() {
        const KEPT: usize = 3;
        let mut assets = store_read_by(KEPT, &[RESIDENCY, TEXT_LAYOUT]);
        // The residency reads every arrival; the text layout stops reading and
        // falls past the cap, so it resyncs whatever is held.
        for i in 0..=KEPT {
            let path = format!("mesh-{i}");
            assets.insert(uuid(&path), copy(&path));
            assert!(matches!(assets.arrivals(RESIDENCY), ArrivalsRead::Since(_)));
        }

        assert_eq!(assets.arrivals_held(), 0);
        assert_eq!(assets.arrivals(TEXT_LAYOUT), ArrivalsRead::Resync);
    }

    /// **A generation is never given twice.**
    ///
    /// Every insert gives its value a new generation, a replacement too; a
    /// uuid removed then inserted again gets one no value had before. A value
    /// not written keeps its own, and a uuid not held has none.
    #[test]
    fn a_generation_is_never_given_twice() {
        let mut assets = Assets::<TestAsset>::new();
        let [rock, moss] = [uuid("rock"), uuid("moss")];
        let mut given = Vec::new();
        let mut write = |assets: &mut Assets<TestAsset>, at: AssetUUID, name: &str| {
            assets.insert(at, copy(name));
            given.push(
                assets
                    .generation(&at)
                    .expect("a held value has a generation"),
            );
        };
        write(&mut assets, rock, "rock v1");
        write(&mut assets, moss, "moss");
        write(&mut assets, rock, "rock v2");
        assets.remove(&rock);
        assert_eq!(assets.generation(&rock), None, "a uuid not held has none");
        write(&mut assets, rock, "rock v3");

        let distinct: HashSet<u64> = given.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            given.len(),
            "no generation twice: {given:?}"
        );
        assert_eq!(
            assets.generation(&moss),
            Some(given[1]),
            "a value not written keeps its generation"
        );
    }

    #[test]
    fn remove_drops_cached_handle() {
        let mut assets = Assets::<TestAsset>::new();
        let uuid = AssetUUID::new_v5("textures/foo.png");
        assets.insert(uuid, AssetHandle::new(TestAsset("hello".into())));

        assert!(assets.contains(&uuid));
        let popped = assets.remove(&uuid);
        assert!(popped.is_some());
        assert!(!assets.contains(&uuid));
        // Removing again returns None (idempotent).
        assert!(assets.remove(&uuid).is_none());
    }

    #[test]
    fn a_first_read_of_changes_lists_every_stored_copy() {
        let mut assets = Assets::<TestAsset>::new();
        assets.insert(uuid("a"), copy("a v1"));
        assets.insert(uuid("b"), copy("b v1"));

        let mut expected = vec![arrived("a", "a v1"), arrived("b", "b v1")];
        expected.sort();
        assert_eq!(changes_now(&assets, RESIDENCY), (expected, vec![], true));
        assert_eq!(
            changes_now(&assets, RESIDENCY),
            (vec![], vec![], false),
            "nothing changed since the first read"
        );
    }

    #[test]
    fn a_reader_past_the_cap_reads_every_stored_copy_in_its_changes() {
        const KEPT: usize = 2;
        let mut assets = store_read_by(KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("a"));
        assets.insert(uuid("b"), copy("b"));
        assets.insert(uuid("c"), copy("c"));
        assets.remove(&uuid("a"));

        let (arrived_now, _, resynced) = changes_now(&assets, RESIDENCY);
        let mut expected = vec![arrived("b", "b"), arrived("c", "c")];
        expected.sort();
        assert_eq!(arrived_now, expected);
        assert!(resynced, "a reader that lost arrivals resyncs");
    }

    #[test]
    fn changes_list_each_uuid_once_with_its_latest_copy() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        assets.insert(uuid("a"), copy("first"));
        assets.insert(uuid("a"), copy("second"));
        assets.insert(uuid("a"), copy("third"));

        assert_eq!(
            changes_now(&assets, RESIDENCY),
            (vec![arrived("a", "third")], vec![], false)
        );
    }

    #[test]
    fn a_copy_removed_since_is_gone() {
        let mut assets = Assets::<TestAsset>::new();
        assets.insert(uuid("a"), copy("a"));
        changes_now(&assets, RESIDENCY);

        assets.remove(&uuid("a"));
        // Landed and removed between two reads: touched, and not held.
        assets.insert(uuid("b"), copy("b"));
        assets.remove(&uuid("b"));

        let mut gone = vec![uuid("a"), uuid("b")];
        gone.sort();
        assert_eq!(changes_now(&assets, RESIDENCY), (vec![], gone, false));
    }

    #[test]
    fn a_copy_gone_then_back_has_arrived() {
        let mut assets = Assets::<TestAsset>::new();
        assets.insert(uuid("a"), copy("first"));
        changes_now(&assets, RESIDENCY);

        assets.remove(&uuid("a"));
        assets.insert(uuid("a"), copy("second"));

        assert_eq!(
            changes_now(&assets, RESIDENCY),
            (vec![arrived("a", "second")], vec![], false)
        );
    }

    #[test]
    fn each_reader_reads_its_own_changes() {
        let mut assets = Assets::<TestAsset>::new();
        changes_now(&assets, RESIDENCY);
        changes_now(&assets, TEXT_LAYOUT);

        assets.insert(uuid("a"), copy("a"));

        let landed_a = (vec![arrived("a", "a")], vec![], false);
        let nothing = (vec![], vec![], false);
        assert_eq!(changes_now(&assets, RESIDENCY), landed_a);
        assert_eq!(changes_now(&assets, RESIDENCY), nothing, "read once");
        assert_eq!(
            changes_now(&assets, TEXT_LAYOUT),
            landed_a,
            "the other reader still has it"
        );
        assert_eq!(changes_now(&assets, TEXT_LAYOUT), nothing, "read once");
    }

    /// **A shed copy keeps its generation.**
    ///
    /// Shed, a value's bytes are dropped: the store holds no value under its
    /// uuid, but keeps its generation and knows it as shed. Restored, it is
    /// held again under the very generation it had.
    #[test]
    fn a_shed_copy_keeps_its_generation() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        let rock = uuid("rock");
        let value = copy("rock");
        assets.insert(rock, value.clone());
        let generation = assets
            .generation(&rock)
            .expect("a held value has a generation");
        let _ = assets.arrivals(RESIDENCY);

        assert!(assets.shed(&rock), "a held value is shed");
        assert_eq!(assets.get(&rock), None, "its bytes are dropped");
        assert!(!assets.contains(&rock), "the store holds no value under it");
        assert!(assets.is_shed(&rock), "it is shed");
        assert!(assets.knows(&rock), "the store still knows it");
        assert_eq!(
            assets.generation(&rock),
            Some(generation),
            "its generation is kept"
        );
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![shed(rock)])
        );

        assert!(
            assets.restore(rock, value.clone()),
            "a shed copy is restored"
        );
        assert_eq!(assets.get(&rock), Some(&value), "its value is held again");
        assert!(!assets.is_shed(&rock), "it is shed no more");
        assert_eq!(
            assets.generation(&rock),
            Some(generation),
            "restored under the generation it kept"
        );
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![restored(rock)])
        );
    }

    /// **Shedding or restoring what is not shed changes nothing.**
    ///
    /// A uuid never held is neither shed nor restored; a copy already shed is
    /// not shed twice; a held value is not restored over. None is recorded.
    #[test]
    fn shedding_or_restoring_what_is_not_shed_changes_nothing() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        let [rock, moss, absent] = [uuid("rock"), uuid("moss"), uuid("absent")];
        let moss_value = copy("moss");
        assets.insert(rock, copy("rock"));
        assets.insert(moss, moss_value.clone());
        let moss_generation = assets.generation(&moss);
        assert!(assets.shed(&rock), "the premise: the rock is shed");
        let _ = assets.arrivals(RESIDENCY);

        assert!(!assets.shed(&absent), "a uuid never held is not shed");
        assert!(!assets.shed(&rock), "a shed copy is not shed twice");
        assert!(
            !assets.restore(absent, copy("absent")),
            "a uuid never held is not restored"
        );
        assert!(!assets.contains(&absent) && !assets.knows(&absent));
        assert!(
            !assets.restore(moss, copy("other moss")),
            "a held value is not restored over"
        );
        assert_eq!(assets.get(&moss), Some(&moss_value), "the held value stays");
        assert_eq!(assets.generation(&moss), moss_generation);
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![]),
            "nothing is recorded"
        );
    }

    /// **The shed copies are listed apart from the values.**
    #[test]
    fn the_shed_copies_are_listed_apart_from_the_values() {
        let mut assets = Assets::<TestAsset>::new();
        let [rock, moss] = [uuid("rock"), uuid("moss")];
        assets.insert(rock, copy("rock"));
        assets.insert(moss, copy("moss"));

        assert!(assets.shed(&rock));

        assert_eq!(
            assets.keys().collect::<Vec<_>>(),
            vec![moss],
            "the values alone"
        );
        assert_eq!(
            assets.shed_keys().collect::<Vec<_>>(),
            vec![rock],
            "the shed copies alone"
        );
    }

    /// **Removing a shed copy is gone, and the store forgets it.**
    #[test]
    fn removing_a_shed_copy_is_gone_and_forgets_it() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        let rock = uuid("rock");
        assets.insert(rock, copy("rock"));
        assert!(assets.shed(&rock), "the premise: the rock is shed");

        assert!(
            assets.remove(&rock).is_none(),
            "a shed copy has no handle to give back"
        );

        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![landed(rock), shed(rock), gone(rock)])
        );
        assert!(!assets.knows(&rock) && !assets.is_shed(&rock));
        assert_eq!(assets.generation(&rock), None, "its generation is let go");
        assert_eq!(assets.shed_keys().count(), 0);
        assert!(
            !assets.restore(rock, copy("rock")),
            "a copy removed is not restored"
        );
    }

    /// **A value inserted over a shed copy is a change.**
    ///
    /// It is another value: it gets a new generation, one no value had, and is
    /// recorded as [`ArrivalKind::Replaced`], the uuid being known to the store.
    #[test]
    fn a_value_inserted_over_a_shed_copy_is_a_change() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        let rock = uuid("rock");
        assets.insert(rock, copy("rock v1"));
        let first = assets.generation(&rock).expect("a generation");
        assert!(assets.shed(&rock), "the premise: the rock is shed");
        let _ = assets.arrivals(RESIDENCY);

        let second_value = copy("rock v2");
        assets.insert(rock, second_value.clone());

        assert!(!assets.is_shed(&rock), "a value is held again");
        assert_eq!(assets.get(&rock), Some(&second_value));
        let second = assets.generation(&rock).expect("a generation");
        assert_ne!(second, first, "another value, another generation");
        assert_eq!(
            assets.arrivals(RESIDENCY),
            ArrivalsRead::Since(vec![replaced(rock)])
        );
    }

    /// **The changes pass over a shed copy and its restore.**
    ///
    /// Neither drops nor brings another copy: a reader of the changes reads
    /// the uuid neither as arrived nor as gone.
    #[test]
    fn the_changes_pass_over_a_shed_copy_and_its_restore() {
        let mut assets = Assets::<TestAsset>::new();
        let value = copy("rock");
        assets.insert(uuid("rock"), value.clone());
        changes_now(&assets, RESIDENCY);

        assert!(assets.shed(&uuid("rock")));
        assert_eq!(
            changes_now(&assets, RESIDENCY),
            (vec![], vec![], false),
            "a shed copy is not gone"
        );

        assert!(assets.restore(uuid("rock"), value));
        assert_eq!(
            changes_now(&assets, RESIDENCY),
            (vec![], vec![], false),
            "a restored copy is no new copy"
        );
    }

    /// **What a shed copy names is kept while it is shed, and only then.**
    #[test]
    fn shed_dependencies_answer_for_a_shed_copy_only() {
        let mut assets = store_read_by(ARRIVALS_KEPT, &[RESIDENCY]);
        let rock = uuid("rock");
        let value = copy("rock");
        assets.insert(rock, value.clone());
        assert_eq!(assets.shed_dependencies(&rock), None, "a held value");

        assert!(assets.shed(&rock));
        assert_eq!(
            assets.shed_dependencies(&rock),
            Some(&[][..]),
            "a shed value keeps what it names: here nothing"
        );

        assert!(assets.restore(rock, value));
        assert_eq!(assets.shed_dependencies(&rock), None, "restored");
    }
}
