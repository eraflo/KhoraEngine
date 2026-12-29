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

//! Whose pages what lands goes on, and which rows it copies there.

use super::*;

/// How many rows give a zone a page of its own here.
const ROWS: usize = 8;

/// The two domains a level's entities have a row in.
const DOMAINS: [SemanticDomain; 2] = [SemanticDomain::Spatial, SemanticDomain::Render];

/// Returns the group and the page of each of `entities` in `domain`, each once.
fn pages_of(world: &World, entities: &[EntityId], domain: SemanticDomain) -> Vec<(PageGroup, u32)> {
    let mut pages: Vec<_> = entities
        .iter()
        .map(|entity| page_of(world, *entity, domain))
        .collect();
    pages.sort_unstable_by_key(|(_, page)| *page);
    pages.dedup();
    pages
}

/// Fails unless all of `entities` are on one page in each domain, of `group`.
#[track_caller]
fn assert_on_one_page(world: &World, entities: &[EntityId], group: PageGroup, context: &str) {
    for domain in DOMAINS {
        let pages = pages_of(world, entities, domain);
        assert_eq!(pages.len(), 1, "{context}: {domain:?} pages {pages:?}");
        assert_eq!(pages[0].0, group, "{context}: whose {domain:?} page");
    }
}

/// In an empty world, and in one whose own rows are of another signature.
#[test]
fn a_big_load_shares_no_page_and_copies_no_row() {
    let level = level(|world| {
        stock(world, 0, 1_000);
    });
    for others in [0, 3] {
        let mut world = World::new();
        for n in 0..others {
            world.spawn((LandedCargo(n.into()), Name::new("the game's")));
        }
        let before = holdings(&world);
        let mut landed = Vec::new();
        let copies = copies_made_by(|| {
            let load = prepared(&world, &level, None);
            landed = land(&mut world, load);
        });

        assert_eq!(copies, 0, "{others} others: the rows copied");
        assert_eq!(landed.len(), 1_000);
        for domain in DOMAINS {
            let pages = pages_of(&world, &landed, domain);
            let [(PageGroup::Game, page)] = pages[..] else {
                panic!("{others} others: one page of the game in {domain:?}, not {pages:?}");
            };
            let rows = &live_rows(&world)[&page];
            assert_eq!(numbers(rows), numbers(&landed), "{others} others");
        }
        assert_all_kept(&before, &holdings(&world), "beside others");
    }
}

#[test]
fn a_load_joins_the_page_the_game_has_already() {
    let mut world = World::new();
    // None of them marked: some of those that land are.
    let mut game = stock(&mut world, 1, 3);
    game.extend(stock(&mut world, 5, 3));
    // It leaves a dead row behind, at the head of the page.
    let apart = world.add_component(game[0], Name::new("apart"));
    apart.expect("new");
    let before = holdings(&world);
    let pages = live_rows(&world).len();
    let homes = DOMAINS.map(|domain| pages_of(&world, &game[1..], domain));

    let load = prepared(&world, &family_of(3), None);
    let family = land(&mut world, load);
    let level = level(|world| {
        stock(world, 200, 10);
    });
    let load = prepared(&world, &level, None);
    let landed = land(&mut world, load);

    let there = DOMAINS.map(|domain| pages_of(&world, &landed, domain));
    assert_eq!(there, homes, "on the game's own page");
    assert_eq!(
        pages_of(&world, &family, SemanticDomain::Render),
        homes[1],
        "whatever they hold in another domain"
    );
    let after = holdings(&world);
    assert_all_kept(&before, &after, "the game's");
    assert_eq!(after.len(), before.len() + 13);
    let cargo: BTreeSet<_> = (landed.iter())
        .map(|entity| after[&number(*entity)].cargo.expect("held"))
        .collect();
    assert_eq!(cargo, (200..210).collect(), "the values that landed");
    // The family's: the parent's list and the children's link are of two more signatures.
    assert_eq!(live_rows(&world).len(), pages + 2);

    maintain(&mut world, 4);
    assert_eq!(holdings(&world), after, "maintained");
}

/// At once, without waiting for the world's maintenance, which finds nothing to move.
#[test]
fn a_load_in_a_zone_takes_a_page_of_its_own_from_the_threshold() {
    let own = PageGroup::Own(zone(1));
    for (count, group) in [(7, PageGroup::Shared), (8, own), (20, own)] {
        for opened in [true, false] {
            let context = format!("{count} rows, opened: {opened}");
            let mut world = World::new();
            world.set_zone_layout(ROWS);
            let game = stock(&mut world, 0, 20);
            let before = holdings(&world);
            let level = level(|world| {
                stock(world, 100, count);
            });

            let mut landed = Vec::new();
            let copies = copies_made_by(|| {
                let load = prepared(&world, &level, opened.then(|| zone(1)));
                // A load of no zone goes to the one active as it lands.
                world.set_active_zone((!opened).then(|| zone(1)));
                landed = land(&mut world, load);
                world.set_active_zone(None);
            });

            assert_eq!(landed.len(), count as usize, "{context}");
            for entity in &landed {
                assert_eq!(world.zone_of(*entity), Some(zone(1)), "{context}");
            }
            assert_on_one_page(&world, &landed, group, &context);
            assert_on_one_page(&world, &game, PageGroup::Game, &context);
            assert_pages_keep_their_zones(&world, &context);
            assert_eq!(copies, 0, "{context}: no page is joined");
            let after = holdings(&world);
            assert_all_kept(&before, &after, &context);

            let homes = DOMAINS.map(|domain| pages_of(&world, &landed, domain));
            let copies = copies_made_by(|| maintain(&mut world, 4));
            assert_eq!(copies, 0, "{context}: maintenance moves nothing");
            let kept = DOMAINS.map(|domain| pages_of(&world, &landed, domain));
            assert_eq!(kept, homes, "{context}: maintained");
            assert_eq!(holdings(&world), after, "{context}: maintained");
        }
    }
}

#[test]
fn small_openings_share_one_page_apart_from_the_games() {
    let mut world = World::new();
    world.set_zone_layout(ROWS);
    let game = stock(&mut world, 0, 5);
    let before = holdings(&world);
    let level = level(|world| {
        stock(world, 100, 3);
    });
    let mut landed = Vec::new();
    for n in [1, 2] {
        let load = prepared(&world, &level, Some(zone(n)));
        landed.extend(land(&mut world, load));
    }
    assert_eq!(landed.len(), 6);
    assert_on_one_page(&world, &landed, PageGroup::Shared, "two zones");
    assert_on_one_page(&world, &game, PageGroup::Game, "the game's");
    assert_pages_keep_their_zones(&world, "two zones");
    assert_all_kept(&before, &holdings(&world), "two zones");
}

#[test]
fn each_signature_of_an_opening_is_grouped_by_its_own_rows() {
    let mut world = World::new();
    world.set_zone_layout(ROWS);
    let level = level(|world| {
        stock(world, 0, 12);
        for n in 50..53 {
            let few = world.spawn((LandedCargo(n.into()), Name::new("few")));
            world.mark_authored(few).expect("alive");
        }
    });
    let load = prepared(&world, &level, Some(zone(1)));
    let landed = land(&mut world, load);

    let is_few = |entity: &EntityId| world.get::<Name>(*entity).is_some();
    let (few, many): (Vec<EntityId>, Vec<EntityId>) = landed.into_iter().partition(is_few);
    assert_eq!((few.len(), many.len()), (3, 12));
    assert_on_one_page(&world, &many, PageGroup::Own(zone(1)), "the many");
    let few = pages_of(&world, &few, SemanticDomain::Spatial);
    assert!(matches!(few[..], [(PageGroup::Shared, _)]), "{few:?}");
    assert_pages_keep_their_zones(&world, "in the end");
}

/// Few enough to share a page if the zone had none of its own.
#[test]
fn a_few_rows_landing_in_a_zone_join_the_page_it_has_of_its_own() {
    let own = PageGroup::Own(zone(1));
    let mut world = World::new();
    world.set_zone_layout(ROWS);
    let many = level(|world| {
        stock(world, 0, 12);
    });
    let load = prepared(&world, &many, Some(zone(1)));
    let mut landed = land(&mut world, load);
    let before = holdings(&world);

    let few = level(|world| {
        stock(world, 100, 3);
    });
    let load = prepared(&world, &few, None);
    world.set_active_zone(Some(zone(1)));
    landed.extend(land(&mut world, load));

    assert_eq!(landed.len(), 15);
    assert_on_one_page(&world, &landed, own, "the few after the many");
    assert_pages_keep_their_zones(&world, "the few after the many");
    assert_all_kept(&before, &holdings(&world), "the many");
}

/// Each time on the pages the time before left empty, in their place.
#[test]
fn a_level_landing_again_and_again_takes_no_more_pages() {
    let level = family_of(12);
    for into in [None, Some(zone(1))] {
        let mut world = World::new();
        world.set_zone_layout(ROWS);
        let mut slots = None;
        for round in 0..5 {
            let load = prepared(&world, &level, into);
            let landed = land(&mut world, load);
            assert_eq!(holdings(&world).len(), 12, "into {into:?}, round {round}");
            let pages = world.storage.pages.len();
            let first = *slots.get_or_insert(pages);
            assert_eq!(pages, first, "into {into:?}, round {round}: the page slots");
            for entity in landed {
                assert!(world.despawn(entity));
            }
        }
    }
}
