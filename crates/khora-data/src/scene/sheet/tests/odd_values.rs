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

//! Values whose shape is a trap: a gauge without end, a map of no order, a
//! field named by a keyword.

use std::hash::{Hash, Hasher};

use khora_core::merge::Gauge;
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::fixtures::SheetHealth;
use super::*;
use crate::scene::save::scene_as_read;
use crate::scene::sheet::Digest;

/// What is owed to each of many, in an order that is not the map's to keep.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SheetLedger {
    owed: HashMap<u32, i32>,
}

/// A pitch, not a number for silence: a key that equals none, itself included.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct SheetPitch(f32);

impl Eq for SheetPitch {}

impl Hash for SheetPitch {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_bits().hash(state);
    }
}

/// How long each pitch is held.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SheetTune {
    held: HashMap<SheetPitch, i32>,
}

/// A field named by a keyword, with a rule of its own.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SheetKeyword {
    #[component(merge = "relative")]
    r#type: i32,
}

/// Both sides empty the same gauge: its maximum stands, so what the player left in it does too.
#[test]
fn a_gauge_whose_maximum_stands_keeps_the_players_amount() {
    for max in [100.0, 1.0e9, 1.0e30, f32::MAX] {
        let of = |current| {
            level(|world| {
                place(world, 1, SheetHealth(Gauge { current, max }));
            })
        };
        let (merged, report) = laid(&of(max), &of(30.1), &of(50.0));
        let gauge = value::<SheetHealth>(&merged, 1).expect("it holds one").0;
        assert_eq!(gauge, Gauge { current: 30.1, max });
        assert_eq!(report, []);
    }
}

/// A map read back lists its entries in another order: it is the same map.
#[test]
fn a_map_is_the_same_whatever_order_it_is_read_in() {
    let below = level(|world| {
        let owed = (0..64).map(|who| (who, who as i32)).collect();
        place(world, 1, SheetLedger { owed });
    });
    let (read, _) = scene_as_read(&below, &[]).expect("reads");
    let sheet = Sheet::between(&below, &read);
    assert!(sheet.is_empty(), "nothing moved: {:?}", sheet.traits);
    let digest = |record| Digest::of(components(record, id(1))["SheetLedger"]);
    assert_eq!(digest(&below), digest(&read));
}

/// A map can hold one key many times, when the key equals nothing: its entries
/// are still the same, whatever their order, and each read is free to change it.
#[test]
fn a_map_that_repeats_a_key_is_the_same_whatever_order_it_is_read_in() {
    let below = level(|world| {
        let held = (0..16).map(|long| (SheetPitch(f32::NAN), long)).collect();
        place(world, 1, SheetTune { held });
    });
    let digest = |record: &SceneRecord| Digest::of(components(record, id(1))["SheetTune"]);
    for _ in 0..64 {
        let (read, _) = scene_as_read(&below, &[]).expect("reads");
        assert_eq!(digest(&below), digest(&read));
        let sheet = Sheet::between(&below, &read);
        assert!(sheet.is_empty(), "nothing moved: {:?}", sheet.traits);
    }
}

/// The rule finds its field by the name a save gives it, without the `r#`.
#[test]
fn a_field_named_by_a_keyword_follows_its_rule() {
    let of = |r#type| {
        level(|world| {
            place(world, 1, SheetKeyword { r#type });
        })
    };
    let (merged, report) = laid(&of(10), &of(13), &of(20));
    assert_same_world(&merged, &of(23));
    assert_eq!(report, []);
}
