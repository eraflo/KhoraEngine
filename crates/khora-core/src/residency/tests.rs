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

use super::*;
use crate::asset::{AssetKind, NamedAsset, NoLocalSource};

/// A CPU asset: a number.
struct Number(u32);
impl Stored for Number {}
impl Asset for Number {
    const KIND: AssetKind = AssetKind::__declare("number");
    type LocalSource = NoLocalSource;
    fn dependencies(&self, _out: &mut Vec<NamedAsset>) {}
}
impl Stored for u32 {}

/// A device that counts what it made and what it was given back.
#[derive(Default)]
struct Counter {
    made: Vec<u32>,
    released: Vec<u32>,
    refuse: bool,
}

/// Doubles a number "on the device".
struct Doubled;

impl Residency for Doubled {
    const NAME: &'static str = "doubled";
    const DEVICE: DeviceClass = DeviceClass::Cpu;
    type Source = Number;
    type Resident = u32;
    type Form = ();
    type Target<'a> = &'a mut Counter;

    fn target(_runtime: &Runtime) -> Option<&'static mut Counter> {
        None
    }

    fn make(source: &Number, _form: (), target: &mut &mut Counter) -> Result<u32, ResidencyError> {
        if target.refuse {
            return Err(ResidencyError::refused(Self::NAME, "refused"));
        }
        target.made.push(source.0);
        Ok(source.0 * 2)
    }

    fn release(resident: &u32, target: &mut &mut Counter) {
        target.released.push(*resident);
    }
}

/// A CPU asset naming two numbers it cannot be made without.
struct Pair(AssetUUID, AssetUUID);
impl Stored for Pair {}
impl Asset for Pair {
    const KIND: AssetKind = AssetKind::__declare("pair");
    type LocalSource = NoLocalSource;
    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.push(NamedAsset::asset(self.0, Number::KIND));
        out.push(NamedAsset::asset(self.1, Number::KIND));
    }
}

/// Adds a pair's numbers "on the device", naming no form of its own.
struct Summed;

impl Residency for Summed {
    const NAME: &'static str = "summed";
    const DEVICE: DeviceClass = DeviceClass::Cpu;
    type Source = Pair;
    type Resident = u32;
    type Form = ();
    type Target<'a> = ();

    fn target(_runtime: &Runtime) -> Option<()> {
        None
    }

    fn make(_source: &Pair, _form: (), _target: &mut ()) -> Result<u32, ResidencyError> {
        Err(ResidencyError::refused(Self::NAME, "makes nothing"))
    }

    fn release(_resident: &u32, _target: &mut ()) {}
}

fn key() -> ResidentKey {
    AssetUUID::new_v5("number")
}

#[test]
fn the_same_source_copy_is_made_once() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    let source = AssetHandle::new(Number(3));
    for _ in 0..3 {
        let resident = store
            .ensure(key(), &source, &mut &mut counter)
            .expect("made");
        assert_eq!(resident, 6);
    }
    assert_eq!(counter.made, vec![3], "made once");
    assert_eq!(store.get(&key()), Some(6));
}

#[test]
fn a_replaced_source_is_made_again_and_the_stale_resident_released() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    store
        .ensure(key(), &AssetHandle::new(Number(3)), &mut &mut counter)
        .expect("made");
    let replaced = AssetHandle::new(Number(5));
    let resident = store
        .ensure(key(), &replaced, &mut &mut counter)
        .expect("made again");
    assert_eq!(resident, 10);
    assert_eq!(counter.made, vec![3, 5]);
    assert_eq!(counter.released, vec![6], "the stale resident goes back");
    assert_eq!(store.len(), 1);
}

#[test]
fn a_failed_make_keeps_the_last_good_resident() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    store
        .ensure(key(), &AssetHandle::new(Number(3)), &mut &mut counter)
        .expect("made");
    counter.refuse = true;
    let refused = store.ensure(key(), &AssetHandle::new(Number(5)), &mut &mut counter);
    assert!(refused.is_err());
    assert_eq!(store.get(&key()), Some(6), "the last good copy stays");
    assert!(counter.released.is_empty());
}

#[test]
fn a_resident_placed_by_hand_is_made_from_its_source_next() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    store.insert(key(), 100);
    let resident = store
        .ensure(key(), &AssetHandle::new(Number(4)), &mut &mut counter)
        .expect("made");
    assert_eq!(resident, 8);
    assert_eq!(counter.released, vec![100]);
}

#[test]
fn evict_releases_the_resident() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    store
        .ensure(key(), &AssetHandle::new(Number(2)), &mut &mut counter)
        .expect("made");
    store.evict(&key(), &mut &mut counter);
    assert!(store.is_empty());
    assert_eq!(counter.released, vec![4]);
}

#[test]
fn evict_all_releases_every_resident() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    for (name, value) in [("one", 1), ("two", 2)] {
        store
            .ensure(
                AssetUUID::new_v5(name),
                &AssetHandle::new(Number(value)),
                &mut &mut counter,
            )
            .expect("made");
    }
    store.insert(AssetUUID::new_v5("by hand"), 100);
    store.evict_all(&mut &mut counter);
    assert!(store.is_empty());
    counter.released.sort_unstable();
    assert_eq!(counter.released, vec![2, 4, 100]);
}

#[test]
fn source_is_the_copy_the_resident_was_made_from() {
    let store = Resident::<Doubled>::new();
    let mut counter = Counter::default();
    assert!(store.source(&key()).is_none(), "nothing kept");
    let copy = AssetHandle::new(Number(3));
    store.ensure(key(), &copy, &mut &mut counter).expect("made");
    assert!(
        store.source(&key()) == Some(copy),
        "the copy it was made from"
    );
    store.insert(key(), 100);
    assert!(store.source(&key()).is_none(), "placed by hand");
}

/// **A target with no room says so; a refusal does not.**
///
/// Only a no-room error is one [`Residency::reclaim`] may help; both name
/// their residency and reason when shown.
#[test]
fn a_no_room_error_may_be_reclaimed_and_a_refusal_may_not() {
    let full = ResidencyError::no_room("atlas", "the page is full");
    let refused = ResidencyError::refused("atlas", "the device is lost");
    assert!(full.no_room, "no room is one reclaim may give back");
    assert!(!refused.no_room, "a refusal is not");
    assert_eq!(full.to_string(), "atlas: the page is full");
    assert_eq!(refused.to_string(), "atlas: the device is lost");
}

/// **A residency gives back no room by default.**
#[test]
fn a_residency_reclaims_nothing_by_default() {
    let mut counter = Counter::default();
    assert!(!Doubled::reclaim(&mut &mut counter));
    assert!(counter.released.is_empty(), "nothing is released");
}

/// **A residency needs its source's dependencies, each in its base form, by default.**
#[test]
fn a_residency_needs_its_dependencies_in_their_base_form_by_default() {
    let (one, two) = (AssetUUID::new_v5("one"), AssetUUID::new_v5("two"));
    let mut needed = Vec::new();
    Summed::needs(&Pair(one, two), &mut needed);
    assert_eq!(
        needed,
        vec![
            Needed {
                kind: Number::KIND,
                uuid: one,
                form: "",
            },
            Needed {
                kind: Number::KIND,
                uuid: two,
                form: "",
            },
        ]
    );
}

/// **A residency derives no form from another by default.**
#[test]
fn a_residency_derives_no_form_by_default() {
    assert_eq!(Summed::derives((), &crate::Runtime::default()), None);
}

/// **A residency that derives no form refuses to derive one, and makes nothing.**
///
/// `derive` is only called for a form `derives` names: by default there is
/// none, so a call is refused, the device left untouched.
#[test]
fn a_residency_that_derives_no_form_refuses_to_derive_one() {
    let mut counter = Counter::default();
    let derived = Doubled::derive(&6, (), &mut &mut counter);
    let Err(refusal) = derived else {
        panic!("a residency that derives no form derived {derived:?}");
    };
    assert_eq!(
        refusal.residency,
        Doubled::NAME,
        "refused by the residency asked"
    );
    assert!(!refusal.no_room, "a refusal, not a target out of room");
    assert!(counter.made.is_empty(), "nothing is made on the device");
}
