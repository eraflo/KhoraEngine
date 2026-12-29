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

//! How many pages the zones of a world cost, and whose rows each holds.

use super::*;

/// How many rows give a zone a page of its own here.
const ROWS: usize = 64;

/// How many pages hold a live row.
fn pages_in_use(world: &World) -> usize {
    live_rows(world).len()
}

/// Makes `count` entities of `zone`, one in three with a second component and one in two
/// with a row in a second domain: three signatures.
fn fill(world: &mut World, zone: Option<ZoneId>, count: i32) -> Vec<EntityId> {
    world.set_active_zone(zone);
    (0..count)
        .map(|n| {
            let entity = world.spawn(Position(n));
            if n % 3 == 0 {
                world.add_component(entity, Velocity(n)).expect("new");
            }
            if n % 2 == 0 {
                world.add_component(entity, RenderId(n)).expect("new");
            }
            entity
        })
        .collect()
}

#[test]
fn a_hundred_small_zones_add_no_page() {
    let (mut world, _) = empty_world();
    let (mut without, _) = empty_world();
    world.set_zone_layout(ROWS);
    without.set_zone_layout(ROWS);
    for n in 0..100 {
        fill(&mut world, Some(zone(n)), 6);
        fill(&mut without, None, 6);
    }
    maintain(&mut world, 3);
    maintain(&mut without, 3);
    assert_eq!(world.zones().count(), 100);
    assert_eq!(pages_in_use(&world), pages_in_use(&without));
    for id in live_rows(&world).into_keys() {
        assert_eq!(world.page_group(id), PageGroup::Shared);
    }

    // The game's own rows stay apart from those of the zones.
    fill(&mut world, None, 6);
    maintain(&mut world, 1);
    assert_eq!(pages_in_use(&world), 2 * pages_in_use(&without));
    assert_pages_keep_their_zones(&world, "with the game's");
}

#[test]
fn a_large_group_has_its_own_page() {
    let (mut world, _) = empty_world();
    world.set_zone_layout(ROWS);
    world.set_active_zone(Some(zone(1)));
    let large: Vec<EntityId> = (0..70).map(|n| world.spawn(Position(n))).collect();
    world.set_active_zone(Some(zone(2)));
    let small: Vec<EntityId> = (0..10).map(|n| world.spawn(Position(n))).collect();
    world.set_active_zone(None);
    let of_the_game: Vec<EntityId> = (0..80).map(|n| world.spawn(Position(n))).collect();
    maintain(&mut world, 1);

    let groups = [
        (&large, PageGroup::Own(zone(1))),
        (&small, PageGroup::Shared),
        (&of_the_game, PageGroup::Game),
    ];
    for (entities, group) in groups {
        for entity in entities {
            assert_eq!(page_of(&world, *entity, SemanticDomain::Spatial).0, group);
        }
    }
    assert_eq!(pages_in_use(&world), 3);

    // The same zone's rows of another signature are another group.
    world.set_active_zone(Some(zone(1)));
    let quick = world.spawn((Position(1), Velocity(1)));
    let joined = world.spawn(Position(71));
    let of = |entity| page_of(&world, entity, SemanticDomain::Spatial);
    assert_eq!(of(quick).0, PageGroup::Shared);
    assert_eq!(
        of(joined),
        of(large[0]),
        "a group with a page is written there"
    );
    assert_pages_keep_their_zones(&world, "in the end");
}

/// However eager the layout is to part the zones.
#[test]
fn with_no_zone_the_pages_are_todays() {
    let (mut world, cast) = empty_world();
    world.set_zone_layout(1);
    settle(&mut world, &cast, None);
    fill(&mut world, None, 200);
    let before = live_rows(&world);
    let rows_of_pages = |world: &World| -> Vec<(u64, usize)> {
        let pages = world.storage.pages.iter();
        pages
            .map(|page| (page.order(), page.entities.len()))
            .collect()
    };
    let mut signatures = HashSet::new();
    for id in before.keys() {
        let page = &world.storage.pages[*id as usize];
        assert_eq!(world.page_group(*id), PageGroup::Game);
        let signature = (page.domain, page.keys.clone());
        assert!(signatures.insert(signature), "one page a signature");
    }

    // Once its dead rows are gone, maintenance finds nothing to do.
    maintain(&mut world, 8);
    let after = rows_of_pages(&world);
    maintain(&mut world, 8);
    assert_eq!(rows_of_pages(&world), after);
    assert_eq!(live_rows(&world).len(), before.len());
}

/// Whether its page goes back in whole, or its rows join those made in the zone meanwhile.
#[test]
fn a_dead_row_that_left_with_its_zone_is_compacted_once_it_is_back() {
    for beside in [false, true] {
        let context = format!("beside others: {beside}");
        let (mut world, _) = empty_world();
        world.set_zone_layout(1);
        world.set_active_zone(Some(zone(1)));
        let made: Vec<EntityId> = (0..4).map(|n| world.spawn(Position(n))).collect();
        maintain(&mut world, 2);
        world.add_component(made[0], Velocity(0)).expect("new");
        let out = world.take_zone_out(zone(1));
        if beside {
            world.spawn(Position(9));
        }
        // What waited for compaction as the zone left is seen to while it is out.
        maintain(&mut world, 2);
        put_in(&mut world, out);
        let rows = |world: &World| -> usize {
            let pages = world.storage.pages.iter();
            pages.map(|page| page.row_count()).sum()
        };
        let alive = 4 + usize::from(beside);
        assert_eq!(rows(&world), alive + 1, "{context}: the dead row is back");
        let before = Seen::of(&world);

        maintain(&mut world, 2);

        assert_eq!(rows(&world), alive, "{context}: no dead row is left");
        assert_eq!(Seen::of(&world), before, "{context}: maintained");
        assert_pages_keep_their_zones(&world, &context);
    }
}
