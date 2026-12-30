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

//! A search for the ids no one names, among values whose own code panics.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;
use crate::scene::SleepSweep;

thread_local! {
    /// Whether writing a [`Seal`] panics.
    static BROKEN: Cell<bool> = const { Cell::new(false) };
}

/// A value whose writing panics while [`BROKEN`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
struct Seal(u32);

impl Serialize for Seal {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        assert!(!BROKEN.get(), "the seal is broken");
        serializer.serialize_newtype_struct("Seal", &self.0)
    }
}

/// A lock of the game's that may name an entity, sealed.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SealedLock {
    key: Option<EntityId>,
    seal: Seal,
}

/// **A search a value panics in is done, and gives nothing back**: one never done would hold
/// back every search after it.
#[test]
fn a_search_a_value_panics_in_is_done_and_gives_nothing_back() {
    let mut trip = Trip::default();
    trip.open(zone(1), &doors(3), None);
    trip.world.spawn(SealedLock::default());
    let sheet = trip.leave(zone(1), &doors(3));
    sheet.write().expect("nothing of the zone is sealed");
    let search = SleepSweep::of(&mut trip.world, vec![Arc::new(sheet)]);

    BROKEN.set(true);
    let ran = catch_unwind(AssertUnwindSafe(|| search.run()));
    BROKEN.set(false);

    assert!(search.is_done(), "left undone, panicked: {}", ran.is_err());
    assert_eq!(search.give_back(&mut trip.world), 0);
    assert_eq!(trip.world.asleep_count(), 3);
}
