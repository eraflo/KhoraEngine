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

//! A world that goes back to a sheet has the zones it had, with who was in each.

use super::*;
use crate::ecs::tests::sheets::entity_ids::assert_none_is_given;
use crate::ecs::tests::sheets::{assert_every_index_serves, last_laid, wipe};

/// All that going back restores: the entities with their zones, and the active zone.
fn state(world: &World) -> (Seen, Option<ZoneId>, Vec<(ZoneId, usize)>) {
    (
        Seen::of(world),
        world.active_zone(),
        world.zones().collect(),
    )
}

#[test]
fn going_back_brings_the_zones_back() {
    for rows in LAYOUTS {
        let Town {
            mut world,
            cast,
            game,
            first,
            second,
        } = town(rows);
        world.set_active_zone(Some(zone(2)));
        let then = state(&world);
        let sheet = world.lay_sheet();

        for round in 0..3 {
            let context = format!("{rows} rows, round {round}");
            // Moved, hung elsewhere, made in a new zone, taken out and put in, forgotten.
            assert!(world.move_to_zone(first[0], None));
            assert!(world.set_parent(game[4], Some(first[5])));
            settle(&mut world, &cast, Some(zone(3)));
            assert!(world.despawn(second[6]));
            let returned = world.take_zone_out(zone(1));
            world.get_mut::<Position>(game[0]).expect("held").0 = 99;
            put_in(&mut world, returned);
            world.set_active_zone(Some(zone(1)));
            let forgotten = world.take_zone_out(zone(2));
            world.forget_zone(forgotten);
            maintain(&mut world, 1);
            assert_ne!(state(&world), then, "{context}: something changed");
            assert_eq!(state(last_laid(&world).1), then, "{context}: the photo");

            wipe(&mut world, sheet);
            assert_eq!(state(&world), then, "{context}: wiped");
            assert_zones_agree(&world, &context);
            assert_pages_keep_their_zones(&world, &context);
        }
        assert_eq!(world.press_sheet(), Some(sheet));
        assert_every_index_serves(&mut world, "pressed");
    }
}

/// While the sheet is laid, the index of an entity it holds waits for the wipe.
#[test]
fn a_zone_forgotten_over_a_sheet_keeps_its_ids_for_it() {
    let Town {
        mut world, first, ..
    } = town(8);
    let then = Seen::of(&world);
    let sheet = world.lay_sheet();
    let out = world.take_zone_out(zone(1));
    world.forget_zone(out);
    assert_none_is_given(&mut world, &first, 20);
    wipe(&mut world, sheet);
    assert_eq!(Seen::of(&world), then, "wiped");
    assert_none_is_given(&mut world, &first, 20);

    wipe(&mut world, sheet);
    let out = world.take_zone_out(zone(1));
    world.forget_zone(out);
    assert_eq!(world.press_sheet(), Some(sheet));
    world.release_unspent();
    let made: HashSet<u32> = (0..100).map(|_| world.spawn(()).index).collect();
    for entity in &first {
        assert!(made.contains(&entity.index), "{entity:?}'s index serves");
    }
}

/// A zone out as the sheet is laid is out once it is wiped: still to be put in, unless it
/// was since.
#[test]
fn a_zone_out_as_a_sheet_is_laid_is_out_once_it_is_wiped() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let whole = Seen::of(&world);
        let out = world.take_zone_out(zone(1));
        let then = state(&world);
        let sheet = world.lay_sheet();
        world.spawn(Position(1));
        wipe(&mut world, sheet);
        assert_eq!(state(&world), then, "{rows} rows: wiped");
        assert_none_is_given(&mut world, &first, 20);

        wipe(&mut world, sheet);
        put_in(&mut world, out);
        assert_eq!(Seen::of(&world), whole, "{rows} rows: put in since");
        wipe(&mut world, sheet);
        assert_eq!(state(&world), then, "{rows} rows: out again");
        for entity in &first {
            assert!(!world.contains(*entity));
        }
        assert_eq!(world.press_sheet(), Some(sheet));
        world.release_unspent();
        let reused = (0..200).map(|_| world.spawn(())).collect::<HashSet<_>>();
        assert_eq!(reused.len(), 200, "{rows} rows: an id given twice");
        assert!(first.iter().all(|entity| !reused.contains(entity)));
    }
}

#[test]
fn sheets_stacked_each_bring_their_zones_back() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let below = state(&world);
        let lower = world.lay_sheet();
        assert!(world.move_to_zone(first[5], Some(zone(2))));
        let out = world.take_zone_out(zone(1));
        world.set_active_zone(Some(zone(3)));
        let above = state(&world);
        let upper = world.lay_sheet();

        world.spawn(Position(1));
        assert!(world.move_to_zone(first[5], None));
        wipe(&mut world, upper);
        assert_eq!(state(&world), above, "{rows} rows: the upper one");
        assert_none_is_given(&mut world, &entities_of(&out), 10);
        wipe(&mut world, upper);

        assert_eq!(world.press_sheet(), Some(upper));
        wipe(&mut world, lower);
        assert_eq!(state(&world), below, "{rows} rows: the lower one");
        let out = put_in_refused(&mut world, out);
        world.forget_zone(out);
        assert_eq!(state(&world), below, "{rows} rows: what was out is stale");
        assert_none_is_given(&mut world, &first, 10);
    }
}
