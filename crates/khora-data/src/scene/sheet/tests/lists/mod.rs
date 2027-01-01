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

//! Lists the player and the level both changed, merged by their elements.

mod elements;
mod fields;
pub(in crate::scene) mod laws;
mod limits;
mod places;
mod script_merges;
mod scripts;

use khora_core::ecs::entity::EntityId;
use khora_core::merge::{Best, Counter, Gauge};
use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::*;

/// What a bag holds one of, its name not its first field.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub(in crate::scene) struct SheetItem {
    pub(in crate::scene) damage: i32,
    pub(in crate::scene) name: String,
    pub(in crate::scene) wear: i32,
    pub(in crate::scene) kills: Counter,
    pub(in crate::scene) longest: Best,
    pub(in crate::scene) health: Gauge,
}

/// One list per kind of element, and two kept whole.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
pub(in crate::scene) struct SheetBag {
    pub(in crate::scene) items: Vec<SheetItem>,
    pub(in crate::scene) names: Vec<String>,
    pub(in crate::scene) ammo: Vec<i32>,
    pub(in crate::scene) friends: Vec<EntityId>,
    #[component(merge = "keep")]
    pub(in crate::scene) kept: Vec<String>,
    #[component(whole)]
    pub(in crate::scene) whole: Vec<String>,
}

/// An item called `name`, as new.
pub(in crate::scene) fn item(name: &str) -> SheetItem {
    worn(name, 0)
}

/// An item called `name`, worn by `wear`.
pub(in crate::scene) fn worn(name: &str, wear: i32) -> SheetItem {
    SheetItem {
        name: name.to_owned(),
        wear,
        ..SheetItem::default()
    }
}

/// `names`, owned.
pub(in crate::scene) fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A bag of `items` alone.
pub(in crate::scene) fn bag(items: &[SheetItem]) -> SheetBag {
    SheetBag {
        items: items.to_vec(),
        ..SheetBag::default()
    }
}

/// A bag of `names` alone.
pub(in crate::scene) fn named(names: &[&str]) -> SheetBag {
    SheetBag {
        names: owned(names),
        ..SheetBag::default()
    }
}

/// A bag of `ammo` alone.
fn loaded_with(ammo: &[i32]) -> SheetBag {
    SheetBag {
        ammo: ammo.to_vec(),
        ..SheetBag::default()
    }
}

/// A level whose entity 1 holds `bag`.
fn bag_level(bag: SheetBag) -> SceneRecord {
    level(|world| {
        place(world, 1, bag);
    })
}

/// What a sheet taken from `was` to `now` makes of the bag `today`.
fn merged(was: SheetBag, now: SheetBag, today: SheetBag) -> (SheetBag, Vec<ReportEntry>) {
    let [was, now, today] = [was, now, today].map(bag_level);
    let (merged, report) = laid(&was, &now, &today);
    (value(&merged, 1).expect("it holds one"), report)
}

/// Asserts a sheet taken from `was` to `now` gives `expected` over `today`, and says nothing.
#[track_caller]
fn assert_merged(was: SheetBag, now: SheetBag, today: SheetBag, expected: &SheetBag) {
    let (merged, report) = merged(was, now, today);
    assert_eq!(&merged, expected);
    assert_eq!(report, [], "{merged:?}");
}

/// Asserts as [`assert_merged`], but for one disagreement said, in the list `field`.
#[track_caller]
fn assert_told(field: &str, [was, now, today]: [SheetBag; 3], expected: &SheetBag) {
    let (merged, report) = merged(was, now, today);
    assert_eq!(&merged, expected);
    let [told] = report.as_slice() else {
        panic!("one disagreement, not {report:?}");
    };
    assert_disagrees(told, "SheetBag", field);
}

/// Asserts `told` says both sides changed something of entity 1, in the `field` of `component`.
#[track_caller]
fn assert_disagrees(told: &ReportEntry, component: &str, field: &str) {
    assert!(told.path.starts_with(field), "{told:?}");
    assert_eq!(
        *told,
        entry(1, component, &told.path, ReportKind::BothChanged)
    );
}
