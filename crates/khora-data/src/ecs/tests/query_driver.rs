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

//! Which domain drives a query over several: the one whose part of the query
//! matches the fewest rows, counted afresh at every run.

use std::any::TypeId;

use khora_core::ecs::entity::EntityId;

use super::clean_pages::{three_domain_world, Chime, Churn, Hush};
use super::{Position, RenderId, RenderTag, Velocity};
use crate::ecs::query::{QueryWalk, Without, WorldQuery};
use crate::ecs::{Children, Component, Light, Parent, QueryMode, SemanticDomain, World};
use crate::scene::{apply, capture_world, Identity};

/// The walk of query `Q` on `world` as it is.
pub(super) fn walk_of<Q: WorldQuery>(world: &World) -> QueryWalk {
    world.query_walk(
        &Q::type_ids(),
        &Q::without_type_ids(),
        &Q::optional_type_ids(),
    )
}

/// The rows of the pages `walk` goes through.
fn rows_walked(world: &World, walk: &QueryWalk) -> usize {
    let pages = walk.pages.iter();
    pages
        .map(|&page_id| world.storage.pages[page_id as usize].row_count())
        .sum()
}

/// The rows every query naming `Position` went through so far.
fn rows_scanned(world: &World) -> u64 {
    let stats = world.component_access_stats(TypeId::of::<Position>());
    stats.expect("`Position` is registered").1
}

/// Fails unless `Q`, which names `Position`, is driven by `driver` over `rows`
/// rows, in its walk and in a run of `query` and of `query_mut`.
fn assert_driven_by<Q>(world: &mut World, driver: SemanticDomain, rows: usize)
where
    Q: crate::ecs::query::ReadOnlyWorldQuery,
{
    let before = rows_scanned(world);
    let _ = world.query::<Q>().count();
    let shared = rows_scanned(world) - before;
    let _ = world.query_mut::<Q>().count();
    let exclusive = rows_scanned(world) - before - shared;
    assert_eq!(
        (shared, exclusive),
        (rows as u64, rows as u64),
        "rows a run of `query`, then of `query_mut`, went through"
    );

    let walk = walk_of::<Q>(world);
    assert_eq!(walk.driver_domain, Some(driver));
    assert_eq!(walk.mode, QueryMode::Transversal);
    assert_eq!(rows_walked(world, &walk), rows);
    let row_plan = &walk.row_plan;
    assert!(
        row_plan.foreign_without.is_empty() && !row_plan.fetch_from_world,
        "a query over several domains already joins every term"
    );
}

/// The items of `found`, sorted.
pub(super) fn sorted<T: Ord>(found: impl Iterator<Item = T>) -> Vec<T> {
    let mut items: Vec<T> = found.collect();
    items.sort();
    items
}

/// What tells `entity` apart from every other, a recycled index included.
pub(super) fn id(entity: EntityId) -> (u32, u32) {
    (entity.index, entity.generation)
}

#[test]
fn the_smallest_matching_part_drives() {
    let mut world = three_domain_world();
    let silent: Vec<EntityId> = (0..500).map(|i| world.spawn(Position(i))).collect();
    let listener = world.spawn((Position(1000), Chime(1)));

    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Audio, 1);

    let walk = walk_of::<(&Position, &Chime)>(&world);
    let in_both = walk.combined_bitset.expect("several domains are joined");
    assert!(in_both.is_set(listener.index));
    assert!(silent.iter().all(|entity| !in_both.is_set(entity.index)));

    let found: Vec<(EntityId, i32, i32)> = world
        .query::<(EntityId, &Position, &Chime)>()
        .map(|(id, position, chime)| (id, position.0, chime.0))
        .collect();
    assert_eq!(found, vec![(listener, 1000, 1)]);
}

#[test]
fn only_the_pages_a_part_matches_are_counted() {
    let mut world = three_domain_world();
    // `Audio` is the fullest domain, but few of its entities hold a `Chime`.
    for _ in 0..500 {
        world.spawn(Hush(1));
    }
    for i in 0..30 {
        world.spawn(Position(i));
    }
    for i in 0..10 {
        world.spawn((Position(100 + i), Chime(i)));
    }

    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Audio, 10);
}

#[test]
fn pages_a_without_filter_excludes_are_not_counted() {
    let mut world = three_domain_world();
    for i in 0..500 {
        world.spawn((Chime(i), Hush(i)));
    }
    for i in 0..30 {
        world.spawn(Position(i));
    }
    for i in 0..10 {
        world.spawn((Position(100 + i), Chime(i)));
    }

    assert_driven_by::<(&Position, &Chime, Without<Hush>)>(&mut world, SemanticDomain::Audio, 10);
    // Without the filter, the excluded pages count and `Spatial` is the smallest.
    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Spatial, 40);
}

#[test]
fn the_driver_follows_the_world_as_it_fills() {
    let mut world = three_domain_world();
    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Spatial, 0);

    for i in 0..50 {
        world.spawn(Position(i));
    }
    for i in 0..5 {
        world.spawn((Position(100 + i), Chime(i)));
    }
    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Audio, 5);

    for i in 0..200 {
        world.spawn(Chime(100 + i));
    }
    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Spatial, 55);
    assert_eq!(world.query::<(&Position, &Chime)>().count(), 5);
}

#[test]
fn a_tie_goes_to_the_first_domain_whatever_the_term_order() {
    let mut world = three_domain_world();
    let position = TypeId::of::<Position>();
    let render = TypeId::of::<RenderId>();
    let chime = TypeId::of::<Chime>();
    let assert_first = |world: &World, state: &str| {
        for (terms, first) in [
            (vec![position, chime], SemanticDomain::Spatial),
            (vec![chime, position], SemanticDomain::Spatial),
            (vec![render, chime], SemanticDomain::Render),
            (vec![chime, render], SemanticDomain::Render),
            (vec![chime, render, position], SemanticDomain::Spatial),
            (vec![render, position, chime], SemanticDomain::Spatial),
        ] {
            let walk = world.query_walk(&terms, &[], &[]);
            assert_eq!(walk.driver_domain, Some(first), "{state}: {terms:?}");
        }
    };

    assert_first(&world, "an empty world");
    for i in 0..3 {
        world.spawn((Position(i), RenderId(i), Chime(i)));
    }
    // Three more rows in each domain, none of them shared.
    for i in 10..13 {
        world.spawn(Chime(i));
        world.spawn(RenderId(i));
        world.spawn(Position(i));
    }
    assert_first(&world, "equal rows");
}

/// Adds 20 `Position`s, then a `Chime` to the first ten, last entity first.
///
/// `Spatial` rows and `Audio` rows are in opposite orders, so the order of a
/// query over both tells which domain drove it.
fn fill_in_opposite_orders(world: &mut World) {
    let entities: Vec<EntityId> = (0..20).map(|i| world.spawn(Position(i))).collect();
    for (i, &entity) in entities.iter().enumerate().take(10).rev() {
        world
            .add_component(entity, Chime(i as i32))
            .expect("the entity holds no `Chime`");
    }
}

#[test]
fn an_earlier_run_on_an_empty_world_changes_no_order() {
    // Repeated, so an order left to chance cannot match every time.
    for round in 0..16 {
        let mut asked_early = three_domain_world();
        assert_eq!(asked_early.query::<(&Position, &Chime)>().count(), 0);
        assert_eq!(
            asked_early.query_mut::<(&mut Position, &Chime)>().count(),
            0
        );
        let mut asked_late = three_domain_world();
        fill_in_opposite_orders(&mut asked_early);
        fill_in_opposite_orders(&mut asked_late);

        let read = |world: &World| -> Vec<(i32, i32)> {
            let items = world.query::<(&Position, &Chime)>();
            items
                .map(|(position, chime)| (position.0, chime.0))
                .collect()
        };
        let early = read(&asked_early);
        assert_eq!(early.len(), 10);
        assert_eq!(early, read(&asked_late), "round {round}: `query`");

        let write = |world: &mut World| -> Vec<(i32, i32)> {
            let items = world.query_mut::<(&mut Position, &Chime)>();
            items
                .map(|(position, chime)| (position.0, chime.0))
                .collect()
        };
        let early = write(&mut asked_early);
        assert_eq!(early.len(), 10);
        assert_eq!(early, write(&mut asked_late), "round {round}: `query_mut`");
    }
}

#[test]
fn one_scene_loaded_into_two_worlds_is_walked_in_one_order() {
    // Parents holding nothing in the hierarchy's domain, as a group of lights does.
    let mut authored = World::new();
    for _ in 0..16 {
        let parent = authored.spawn(Light::default());
        let child = authored.spawn(Light::default());
        assert!(authored.set_parent(child, Some(parent)));
    }
    let scene = capture_world(&authored).expect("the scene is captured");

    let load = || {
        let mut world = World::new();
        apply(&mut world, &scene, Identity::Keep).expect("the scene loads");
        world
    };
    let (first, second) = (load(), load());

    let children = |world: &World| -> Vec<EntityId> {
        let items = world.query::<(EntityId, &Parent)>();
        items.map(|(entity, _)| entity).collect()
    };
    assert_eq!(children(&first), children(&second), "the children");
    let parents = |world: &World| -> Vec<EntityId> {
        let items = world.query::<(EntityId, &Children)>();
        items.map(|(entity, _)| entity).collect()
    };
    assert_eq!(parents(&first).len(), 16);
    assert_eq!(parents(&first), parents(&second), "the parents");
}

#[test]
fn a_part_no_page_matches_yields_nothing() {
    /// A component no world registers.
    #[derive(Debug, Clone, Copy)]
    struct Unregistered;
    impl Component for Unregistered {}

    let mut world = three_domain_world();
    for i in 0..50 {
        world.spawn((Position(i), RenderId(i)));
    }

    // Registered, but nobody holds one.
    assert_driven_by::<(&Position, &Chime)>(&mut world, SemanticDomain::Audio, 0);
    assert_eq!(world.query::<(&Position, &Chime)>().count(), 0);
    assert_eq!(world.query_mut::<(&mut Position, &Chime)>().count(), 0);

    // Unknown to the world, next to a term of one domain, then of two.
    let one = walk_of::<(&Position, &Unregistered)>(&world);
    assert_eq!(one.pages, Vec::<u32>::new());
    let two = walk_of::<(&Position, &RenderId, &Unregistered)>(&world);
    assert_eq!(two.pages, Vec::<u32>::new());
    let alone = walk_of::<&Unregistered>(&world);
    assert_eq!(alone.pages, Vec::<u32>::new());
    assert_eq!(world.query::<(&Position, &Unregistered)>().count(), 0);
    let both = world.query_mut::<(&mut Position, &RenderId, &Unregistered)>();
    assert_eq!(both.count(), 0);
}

/// Fails if a query over the world of `churn` yields other items than `get` finds.
fn assert_queries_yield_what_get_finds(churn: &mut Churn, context: &str) {
    let world = &churn.world;
    let live = &churn.live;
    let position = |e: EntityId| world.get::<Position>(e).map(|c| c.0);
    let velocity = |e: EntityId| world.get::<Velocity>(e).map(|c| c.0);
    let render = |e: EntityId| world.get::<RenderId>(e).map(|c| c.0);
    let tagged = |e: EntityId| world.get::<RenderTag>(e).is_some();
    let chime = |e: EntityId| world.get::<Chime>(e).map(|c| c.0);

    let two = world.query::<(EntityId, &Position, &RenderId)>();
    assert_eq!(
        sorted(two.map(|(e, p, r)| (id(e), p.0, r.0))),
        sorted(
            live.iter()
                .filter_map(|&e| Some((id(e), position(e)?, render(e)?)))
        ),
        "{context}: two domains"
    );

    let three = world.query::<(EntityId, &Position, &RenderId, &Chime)>();
    assert_eq!(
        sorted(three.map(|(e, p, r, c)| (id(e), p.0, r.0, c.0))),
        sorted(
            live.iter()
                .filter_map(|&e| Some((id(e), position(e)?, render(e)?, chime(e)?)))
        ),
        "{context}: three domains"
    );

    let without = world.query::<(EntityId, &Position, &Chime, Without<RenderTag>)>();
    assert_eq!(
        sorted(without.map(|(e, p, c, _)| (id(e), p.0, c.0))),
        sorted(live.iter().filter(|&&e| !tagged(e)).filter_map(|&e| Some((
            id(e),
            position(e)?,
            chime(e)?
        )))),
        "{context}: two domains without a component of a third"
    );

    let foreign = world.query::<(EntityId, &Position, Without<RenderTag>)>();
    assert_eq!(
        sorted(foreign.map(|(e, p, _)| (id(e), p.0))),
        sorted(
            live.iter()
                .filter(|&&e| !tagged(e))
                .filter_map(|&e| Some((id(e), position(e)?)))
        ),
        "{context}: one domain without a component of another"
    );

    let optional = world.query::<(EntityId, &RenderId, &Chime, Option<&Velocity>)>();
    assert_eq!(
        sorted(optional.map(|(e, r, c, v)| (id(e), r.0, c.0, v.map(|v| v.0)))),
        sorted(
            live.iter()
                .filter_map(|&e| Some((id(e), render(e)?, chime(e)?, velocity(e))))
        ),
        "{context}: two domains and an optional component of a third"
    );

    let expected = sorted(
        live.iter()
            .filter_map(|&e| Some((id(e), position(e)?, chime(e)?))),
    );
    let exclusive = churn.world.query_mut::<(EntityId, &mut Position, &Chime)>();
    assert_eq!(
        sorted(exclusive.map(|(e, p, c)| (id(e), p.0, c.0))),
        expected,
        "{context}: two domains, for writing"
    );
}

#[test]
fn a_query_over_domains_yields_what_get_finds() {
    for seed in 1..=8 {
        let mut churn = Churn::new(seed);
        for step in 0..300 {
            let context = format!("seed {seed}, step {step}, {}", churn.step());
            assert_queries_yield_what_get_finds(&mut churn, &context);
        }
    }
}
