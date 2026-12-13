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
use crate::asset::{AssetKind, AssetUUID, NamedAsset, NoLocalSource};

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

    fn make(
        _uuid: crate::asset::AssetUUID,
        source: &Number,
        _form: (),
        target: &mut &mut Counter,
    ) -> Result<u32, ResidencyError> {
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

    fn make(
        _uuid: crate::asset::AssetUUID,
        _source: &Pair,
        _form: (),
        _target: &mut (),
    ) -> Result<u32, ResidencyError> {
        Err(ResidencyError::refused(Self::NAME, "makes nothing"))
    }

    fn release(_resident: &u32, _target: &mut ()) {}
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

/// **A residency carries no copy by default**: each is made again from its
/// source once room is given back, and the device is left untouched.
#[test]
fn a_residency_carries_no_copy_by_default() {
    let mut counter = Counter::default();
    assert!(Doubled::carry(&6, &mut &mut counter).is_none());
    assert!(counter.made.is_empty(), "nothing is made on the device");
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
    let derived = Doubled::derive(crate::asset::AssetUUID::new(), &6, (), &mut &mut counter);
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
