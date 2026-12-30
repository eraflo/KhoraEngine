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

//! What a zone left keeps, written at once, late, or not at all.

use khora_core::asset::AssetUUID;
use khora_core::renderer::api::gpu_scene::Mesh;

use super::*;
use crate::ecs::AssetRef;
use crate::scene::record::ReportKind;

/// A wood of three trees, 1 to 3, the third holding a lock.
fn wood() -> SceneRecord {
    level(|world| {
        for n in [1, 2, 3] {
            put(world, n, &format!("Tree {n}"), n as f32);
        }
        let third = at(world, 3);
        world
            .add_component(third, ZoneLock::default())
            .expect("new");
    })
}

/// Writes nothing for as long as it lives.
struct DryPen;

impl DryPen {
    fn new() -> Self {
        DRY.set(true);
        Self
    }
}

impl Drop for DryPen {
    fn drop(&mut self) {
        DRY.set(false);
    }
}

/// The wood opened, a tree felled, one moved, one marked and unlocked, and a cabin built;
/// then left.
fn walked() -> (Trip, ZoneSheet) {
    let mut trip = Trip::default();
    trip.open(zone(1), &wood(), None);
    trip.world.set_active_zone(Some(zone(1)));
    let [felled, moved, marked] = [1, 2, 3].map(|n| trip.at(zone(1), n));
    assert!(trip.world.despawn(felled));
    let there = Transform::from_translation(Vec3::new(20.0, 0.0, 0.0));
    assert!(trip.world.set_component(moved, there));
    let ink = ZoneLedger { ink: Ink(7) };
    trip.world.add_component(marked, ink).expect("new");
    let unlocked = trip.world.remove_component::<ZoneLock>(marked);
    assert!(unlocked.is_ok(), "it had a lock");
    trip.world.spawn((Name::new("Cabin"), there));
    let sheet = trip.leave(zone(1), &wood());
    assert_eq!(trip.world.entity_count(), 0, "the zone is left");
    (trip, sheet)
}

/// Asserts zone 1 is as [`walked`] left it.
#[track_caller]
fn assert_walked(trip: &Trip) {
    assert!(trip.called("Tree 1").is_empty(), "it is felled");
    let [moved, marked] = [2, 3].map(|n| trip.at(zone(1), n));
    assert_eq!(trip.x(moved), 20.0);
    assert_eq!(trip.x(marked), 3.0, "as the level says");
    let ledger = trip.world.get::<ZoneLedger>(marked);
    assert_eq!(ledger, Some(&ZoneLedger { ink: Ink(7) }));
    assert!(trip.world.get::<ZoneLock>(marked).is_none());
    let cabins = trip.called("Cabin");
    assert_eq!(cabins.len(), 1);
    assert_eq!(trip.world.zone_of(cabins[0]), Some(zone(1)));
    assert_eq!(trip.world.entity_count(), 3);
}

/// **A sheet is written once, by whoever asks first**, and knows its level throughout.
#[test]
fn a_sheet_is_written_once() {
    let (_trip, sheet) = walked();
    let level = AssetUUID::new_v5(LEVEL);
    assert_eq!((sheet.level(), sheet.is_written()), (level, false));
    assert_eq!(sheet.problem(), None);

    assert_eq!(sheet.write(), Ok(()));

    assert!(sheet.is_written());
    let _dry = DryPen::new();
    assert_eq!(sheet.write(), Ok(()), "nothing is written again");
    assert_eq!((sheet.level(), sheet.problem()), (level, None));
    assert_eq!(sheet.left_out(), []);
}

/// **A zone is found as it was left**, whether its sheet was written meanwhile or not.
#[test]
fn a_zone_is_found_as_it_was_left() {
    for written in [true, false] {
        let (mut trip, sheet) = walked();
        if written {
            sheet.write().expect("it is written");
        }

        assert_eq!(trip.open(zone(1), &wood(), Some(&sheet)), []);

        assert_walked(&trip);
        assert!(sheet.is_written(), "whoever needs it writes it");
    }
}

/// **The level's newer edits are there**, and what the player did over them.
#[test]
fn a_level_edited_since_is_found_with_what_was_done_in_it() {
    let (mut trip, sheet) = walked();
    let today = edited(&wood(), |world| {
        for (n, x) in [(1, 100.0), (2, 200.0), (3, 300.0)] {
            let place = Transform::from_translation(Vec3::new(x, 0.0, 0.0));
            let tree = at(world, n);
            assert!(world.set_component(tree, place));
        }
        put(world, 4, "Well", 4.0);
    });

    trip.open(zone(1), &today, Some(&sheet));

    let [moved, marked, well] = [2, 3, 4].map(|n| trip.at(zone(1), n));
    assert!(trip.called("Tree 1").is_empty(), "it stays felled");
    assert_eq!(trip.x(moved), 20.0, "the player's");
    assert_eq!(trip.x(marked), 300.0, "the level's");
    assert_eq!(trip.name(well).as_deref(), Some("Well"));
}

/// **A sheet is of the zone as it was**, whatever becomes of it since.
#[test]
fn a_sheet_holds_the_zone_as_it_was_taken() {
    let mut trip = Trip::default();
    trip.open(zone(1), &wood(), None);
    let tree = trip.at(zone(1), 1);
    trip.world
        .get_mut::<Transform>(tree)
        .expect("placed")
        .translation
        .x = 50.0;
    let gone = trip.world.take_zone_out(zone(1));
    let level = AssetUUID::new_v5(LEVEL);
    let directory = trip.world.directory();
    let sheet = ZoneSheet::of(&gone, level, file(&wood()), trip.stamps.clone(), directory);
    trip.world.put_zone_in(gone).expect("nothing changed");
    trip.world
        .get_mut::<Transform>(tree)
        .expect("placed")
        .translation
        .x = 90.0;
    assert_eq!(sheet.write(), Ok(()));
    drop(trip.world.take_zone_out(zone(1)));

    trip.open(zone(1), &wood(), Some(&sheet));

    assert_eq!(trip.x(trip.at(zone(1), 1)), 50.0);
}

/// **A sheet that cannot be written keeps what it holds**, says why, and is written once
/// it can be.
#[test]
fn a_sheet_that_cannot_be_written_keeps_what_it_holds() {
    let (mut trip, sheet) = walked();
    {
        let _dry = DryPen::new();
        let refused = sheet.write().expect_err("the pen is dry");
        assert!(refused.contains("the pen is dry"), "{refused}");
        assert_eq!(sheet.problem(), Some(refused));
        assert!(!sheet.is_written());
        let opened = trip.try_open(zone(1), &wood(), Some(&sheet));
        let failed = opened.expect_err("its sheet cannot be read");
        assert!(failed.message.contains("the pen is dry"), "{failed}");
        assert_eq!(trip.world.entity_count(), 0, "nothing of it came");
    }

    assert_eq!(sheet.write(), Ok(()));

    assert_eq!((sheet.is_written(), sheet.problem()), (true, None));
    trip.open(zone(1), &wood(), Some(&sheet));
    assert_walked(&trip);
}

/// **What only this session holds is left out, and said** once the sheet is written.
#[test]
fn a_mesh_made_in_code_is_left_out_of_a_sheet_and_said() {
    let mut trip = Trip::default();
    trip.open(zone(1), &wood(), None);
    let tree = trip.at(zone(1), 2);
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    trip.world.add_component(tree, made).expect("new");
    let sheet = trip.leave(zone(1), &wood());

    sheet.write().expect("the rest is written");

    let left_out = sheet.left_out();
    let [entry] = left_out.as_slice() else {
        panic!("one value is left out, not {left_out:?}");
    };
    assert_eq!(entry.component.as_deref(), Some("AssetRef<Mesh>"));
    assert_eq!(entry.kind, ReportKind::NotSaved);
}
