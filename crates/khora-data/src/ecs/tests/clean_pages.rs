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

//! When a page may hold dead rows: from the move that leaves one until the
//! page's compaction. Every row of any other page is live in each domain the
//! page's keys name.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;

use super::runtime_components::declare;
use super::tick_invariants::Rng;
use super::{total_rows, Position, RenderId, RenderTag, Velocity};
use crate::ecs::query::Without;
use crate::ecs::{
    AudioListener, Component, ComponentBundle, ComponentKey, ComponentPage, Light, Name, PageIndex,
    SemanticDomain, Transform, World,
};
use crate::scene::{apply, capture_subtree, capture_world, prepare, Identity};

/// An `Audio` component holding a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chime(pub(super) i32);
impl Component for Chime {}

/// A second `Audio` component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Hush;
impl Component for Hush {}

/// A world storing two components in each of `Spatial`, `Render` and `Audio`.
pub(super) fn three_domain_world() -> World {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);
    world.register_component::<RenderId>(SemanticDomain::Render);
    world.register_component::<RenderTag>(SemanticDomain::Render);
    world.register_component::<Chime>(SemanticDomain::Audio);
    world.register_component::<Hush>(SemanticDomain::Audio);
    world
}

/// Random spawns, component moves, domains given up, despawns and compactions
/// of one page at a time.
pub(super) struct Churn {
    /// The world the operations run on.
    pub(super) world: World,
    /// Its entities, those left without a component included.
    pub(super) live: Vec<EntityId>,
    rng: Rng,
    /// The last value a component was given: no two hold the same.
    value: i32,
}

impl Churn {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            world: three_domain_world(),
            live: Vec::new(),
            rng: Rng::new(seed),
            value: 0,
        }
    }

    /// Runs one random operation and returns what it was.
    pub(super) fn step(&mut self) -> String {
        let operation = self.rng.below(10);
        if operation < 3 || self.live.is_empty() {
            return self.spawn();
        }
        let at = self.rng.below(self.live.len());
        let entity = self.live[at];
        match operation {
            3..=5 => match self.rng.below(5) {
                0 => self.toggle(entity, Position),
                1 => self.toggle(entity, Velocity),
                2 => self.toggle(entity, RenderId),
                3 => self.toggle(entity, |_| RenderTag),
                _ => self.toggle(entity, Chime),
            },
            6 | 7 => {
                let domain = ALL_THREE[self.rng.below(ALL_THREE.len())];
                give_up(&mut self.world, entity, domain);
                format!("{entity:?} gives up {domain:?}")
            }
            8 => {
                self.live.swap_remove(at);
                assert!(self.world.despawn(entity), "{entity:?} is alive");
                format!("despawn {entity:?}")
            }
            _ => {
                self.world.run_compaction(1);
                "compact one page".to_owned()
            }
        }
    }

    fn spawn(&mut self) -> String {
        self.value += 1;
        let v = self.value;
        let world = &mut self.world;
        let entity = match self.rng.below(6) {
            0 => world.spawn(Position(v)),
            1 => world.spawn(Chime(v)),
            2 => world.spawn((Position(v), RenderId(v))),
            3 => world.spawn((RenderId(v), Chime(v))),
            4 => world.spawn((Position(v), Velocity(v), RenderId(v), RenderTag)),
            _ => world.spawn((Position(v), RenderId(v), Chime(v))),
        };
        self.live.push(entity);
        format!("spawn {entity:?}")
    }

    /// Takes `C` off `entity` if it holds one, gives it `make`'s otherwise.
    fn toggle<C: Component>(&mut self, entity: EntityId, make: impl Fn(i32) -> C) -> String {
        let name = std::any::type_name::<C>();
        if self.world.get::<C>(entity).is_some() {
            self.world
                .remove_component::<C>(entity)
                .expect("the entity holds it");
            format!("{entity:?} loses {name}")
        } else {
            self.value += 1;
            self.world
                .add_component(entity, make(self.value))
                .expect("the entity does not hold it");
            format!("{entity:?} gains {name}")
        }
    }
}

/// The domains [`three_domain_world`] stores components in.
const ALL_THREE: [SemanticDomain; 3] = [
    SemanticDomain::Spatial,
    SemanticDomain::Render,
    SemanticDomain::Audio,
];

/// Removes every component `entity` holds in `domain`, one of [`ALL_THREE`].
fn give_up(world: &mut World, entity: EntityId, domain: SemanticDomain) -> Option<PageIndex> {
    match domain {
        SemanticDomain::Spatial => world.remove_component_domain::<Position>(entity),
        SemanticDomain::Render => world.remove_component_domain::<RenderId>(entity),
        SemanticDomain::Audio => world.remove_component_domain::<Chime>(entity),
        other => panic!("no test component is stored in {other:?}"),
    }
}

/// `entity`'s row in `domain`, `None` if it is dead or has none there.
fn location(world: &World, entity: EntityId, domain: SemanticDomain) -> Option<PageIndex> {
    let (id, metadata) = world.entities.get(entity.index as usize)?;
    if *id != entity {
        return None;
    }
    let locations = &metadata.as_ref()?.locations;
    locations.get(domain)
}

/// Whether `entity`'s bit is set among the entities of `domain`.
fn has_bit(world: &World, entity: EntityId, domain: SemanticDomain) -> bool {
    world.storage.domain_bitsets[domain.index()].is_set(entity.index)
}

/// The page holding `entity`'s row in `domain`.
fn page_in(world: &World, entity: EntityId, domain: SemanticDomain) -> &ComponentPage {
    let at = location(world, entity, domain)
        .unwrap_or_else(|| panic!("{entity:?} has no row in {domain:?}"));
    &world.storage.pages[at.page_id as usize]
}

/// The domains the keys of `page` name.
fn domains_of(world: &World, page: &ComponentPage) -> Vec<SemanticDomain> {
    SemanticDomain::ALL
        .into_iter()
        .filter(|domain| {
            page.keys
                .iter()
                .any(|key| world.storage.registry.domain_of(*key) == Some(*domain))
        })
        .collect()
}

/// The ids of the pages that may hold dead rows.
fn pages_with_orphans(world: &World) -> Vec<usize> {
    let pages = world.storage.pages.iter().enumerate();
    pages
        .filter(|(_, page)| page.has_orphans)
        .map(|(id, _)| id)
        .collect()
}

/// Fails if a row of a page without orphans is not its entity's in a domain of the page.
fn assert_clean_pages_are_live(world: &World, context: &str) {
    for (page_id, page) in world.storage.pages.iter().enumerate() {
        if page.has_orphans {
            continue;
        }
        for domain in domains_of(world, page) {
            for (row, entity) in page.entities.iter().enumerate() {
                let here = PageIndex {
                    page_id: page_id as u32,
                    row_index: row as u32,
                };
                assert_eq!(
                    location(world, *entity, domain),
                    Some(here),
                    "{context}: page {page_id} says it has no orphans, yet its row {row} is \
                     not {entity:?}'s in {domain:?}"
                );
            }
        }
    }
}

/// Fails if an entity of `live` is located, in some domain, on a row without a
/// component of it, or if its bit there says otherwise than its location.
fn assert_located_where_it_has_components(world: &World, live: &[EntityId], context: &str) {
    for &entity in live {
        for domain in SemanticDomain::ALL {
            let at = location(world, entity, domain);
            assert_eq!(
                has_bit(world, entity, domain),
                at.is_some(),
                "{context}: {entity:?}'s bit in {domain:?}"
            );
            if at.is_some() {
                let page = page_in(world, entity, domain);
                assert!(
                    domains_of(world, page).contains(&domain),
                    "{context}: {entity:?} is located in {domain:?} on a page without a \
                     component of it"
                );
            }
        }
    }
}

#[test]
fn a_page_has_orphans_from_a_migration_until_its_compaction() {
    let mut world = three_domain_world();
    let first = world.spawn(RenderId(1));
    let second = world.spawn(RenderId(2));
    let third = world.spawn(RenderId(3));
    let source = location(&world, first, SemanticDomain::Render)
        .expect("spawned with a Render component")
        .page_id as usize;
    assert_eq!(
        pages_with_orphans(&world),
        Vec::<usize>::new(),
        "after spawns"
    );

    assert!(world.despawn(second));
    assert_eq!(
        pages_with_orphans(&world),
        Vec::<usize>::new(),
        "after a despawn"
    );

    world.add_component(first, RenderTag).expect("registered");
    assert_eq!(
        pages_with_orphans(&world),
        vec![source],
        "the page left behind has one, the page joined has none"
    );

    // Neither changes what the page already holds.
    world.spawn(RenderId(4));
    assert!(world.despawn(third));
    assert_eq!(pages_with_orphans(&world), vec![source]);

    while world.run_compaction(1) > 0 {}
    assert_eq!(pages_with_orphans(&world), Vec::<usize>::new(), "compacted");

    // A second life: a removal leaves a row behind as an addition does.
    let joined = location(&world, first, SemanticDomain::Render)
        .expect("still holds Render components")
        .page_id as usize;
    world
        .remove_component::<RenderTag>(first)
        .expect("the entity holds it");
    assert_eq!(pages_with_orphans(&world), vec![joined]);

    // The compaction empties this page: its slot starts clean for its next signature.
    while world.run_compaction(1) > 0 {}
    assert_eq!(world.storage.pages[joined].row_count(), 0);
    assert_eq!(pages_with_orphans(&world), Vec::<usize>::new());
    let chime = world.spawn(Chime(1));
    assert_eq!(
        location(&world, chime, SemanticDomain::Audio).map(|at| at.page_id as usize),
        Some(joined),
        "the freed slot is reused"
    );
    assert_eq!(pages_with_orphans(&world), Vec::<usize>::new());
}

#[test]
fn every_row_of_a_page_without_orphans_is_live_in_each_of_its_domains() {
    for seed in 1..=8 {
        let mut churn = Churn::new(seed);
        for step in 0..300 {
            let context = format!("seed {seed}, step {step}, {}", churn.step());
            assert_clean_pages_are_live(&churn.world, &context);
            assert_located_where_it_has_components(&churn.world, &churn.live, &context);
        }

        // Compacted, no page may keep saying it has some.
        while churn.world.run_compaction(4) > 0 {}
        assert_eq!(pages_with_orphans(&churn.world), Vec::<usize>::new());
        assert_clean_pages_are_live(&churn.world, &format!("seed {seed}, compacted"));
    }
}

#[test]
fn giving_up_a_domain_moves_the_others_to_a_page_without_it() {
    let mut world = three_domain_world();
    world.observe(ComponentKey::of::<RenderId>());
    world.observe(ComponentKey::of::<Chime>());
    let neighbour = world.spawn((
        Position(1),
        Velocity(1),
        RenderId(10),
        RenderTag,
        Chime(100),
    ));
    let entity = world.spawn((
        Position(2),
        Velocity(3),
        RenderId(20),
        RenderTag,
        Chime(200),
    ));
    let written_at = |world: &World| {
        (
            world.carried_tick(entity, ComponentKey::of::<RenderId>()),
            world.carried_tick(entity, ComponentKey::of::<Chime>()),
        )
    };
    // The two kept components are written at two different ticks, both past.
    world.end_run();
    assert!(world.set_component(entity, Chime(201)));
    world.end_run();
    let ticks_before = written_at(&world);
    assert_ne!(ticks_before.0, ticks_before.1);
    let old = location(&world, entity, SemanticDomain::Spatial).expect("holds a Position");
    let rows_before = total_rows(&world);

    let returned = world.remove_component_domain::<Position>(entity);

    assert_eq!(returned, Some(old), "the row left behind is returned");
    assert_eq!(world.get::<Position>(entity), None);
    assert_eq!(world.get::<Velocity>(entity), None);
    assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(20)));
    assert_eq!(world.get::<RenderTag>(entity), Some(&RenderTag));
    assert_eq!(world.get::<Chime>(entity), Some(&Chime(201)));
    for domain in SemanticDomain::ALL {
        assert_ne!(
            location(&world, entity, domain),
            Some(old),
            "the old row is dead in {domain:?}"
        );
    }
    for domain in [SemanticDomain::Render, SemanticDomain::Audio] {
        let page = page_in(&world, entity, domain);
        assert!(
            !domains_of(&world, page).contains(&SemanticDomain::Spatial),
            "{domain:?} is stored apart from what was given up"
        );
    }
    assert!(!has_bit(&world, entity, SemanticDomain::Spatial));
    assert_eq!(
        written_at(&world),
        ticks_before,
        "a component moved is not a component written"
    );
    assert_eq!(
        total_rows(&world),
        rows_before + 1,
        "one move, not one per component"
    );
    assert_eq!(pages_with_orphans(&world), vec![old.page_id as usize]);
    let without: Vec<i32> = world
        .query::<(&RenderId, Without<Position>)>()
        .map(|(render, _)| render.0)
        .collect();
    assert_eq!(without, vec![20], "a filter on what was given up finds it");

    while world.run_compaction(1) > 0 {}
    assert_eq!(total_rows(&world), rows_before);
    assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(20)));
    assert_eq!(world.get::<Chime>(entity), Some(&Chime(201)));
    assert_eq!(world.get::<Position>(neighbour), Some(&Position(1)));
    assert_eq!(world.get::<Chime>(neighbour), Some(&Chime(100)));
}

#[test]
fn giving_up_a_domain_stored_alone_moves_no_row() {
    let mut world = three_domain_world();
    let entity = world.spawn((Position(1), Velocity(2)));
    world.add_component(entity, RenderId(3)).expect("no Render");
    let old = location(&world, entity, SemanticDomain::Spatial).expect("holds a Position");
    let render = location(&world, entity, SemanticDomain::Render);
    let rows_before = total_rows(&world);

    assert_eq!(world.remove_component_domain::<Position>(entity), Some(old));

    assert_eq!(total_rows(&world), rows_before);
    assert_eq!(location(&world, entity, SemanticDomain::Spatial), None);
    assert_eq!(location(&world, entity, SemanticDomain::Render), render);
    assert_eq!(pages_with_orphans(&world), vec![old.page_id as usize]);
}

#[test]
fn a_domain_whose_last_component_leaves_a_shared_row_is_left() {
    let mut world = three_domain_world();
    let entity = world.spawn((Position(1), Velocity(2), RenderId(3), Chime(4)));

    world
        .remove_component::<Position>(entity)
        .expect("the entity holds it");
    assert!(
        location(&world, entity, SemanticDomain::Spatial).is_some(),
        "Velocity keeps the entity in Spatial"
    );
    assert!(has_bit(&world, entity, SemanticDomain::Spatial));

    world
        .remove_component::<Velocity>(entity)
        .expect("the entity holds it");
    assert_eq!(
        location(&world, entity, SemanticDomain::Spatial),
        None,
        "nothing is left in Spatial"
    );
    assert!(!has_bit(&world, entity, SemanticDomain::Spatial));
    assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(3)));
    assert_eq!(world.get::<Chime>(entity), Some(&Chime(4)));
    assert_eq!(
        world.remove_component_domain::<Position>(entity),
        None,
        "there is nothing left to give up"
    );

    world
        .add_component(entity, Position(5))
        .expect("the entity does not hold it");
    assert!(has_bit(&world, entity, SemanticDomain::Spatial));
    while world.run_compaction(1) > 0 {}
    let rows: Vec<(EntityId, i32, i32, i32)> = world
        .query::<(EntityId, &Position, &RenderId, &Chime)>()
        .map(|(id, position, render, chime)| (id, position.0, render.0, chime.0))
        .collect();
    assert_eq!(rows, vec![(entity, 5, 3, 4)]);
}

/// Three entities holding `bundle` alone on their page, in `domain`.
fn three_of<B: ComponentBundle + Copy>(
    world: &mut World,
    domain: SemanticDomain,
    bundle: B,
) -> (SemanticDomain, [EntityId; 3]) {
    (domain, std::array::from_fn(|_| world.spawn(bundle)))
}

/// Compacts one page and returns the pages that lost rows.
fn compact_one(world: &mut World) -> Vec<usize> {
    let rows = |world: &World| -> Vec<usize> {
        let pages = world.storage.pages.iter();
        pages.map(ComponentPage::row_count).collect()
    };
    let before = rows(world);
    assert_eq!(world.run_compaction(1), 1, "a page is waiting");
    let after = rows(world);
    (0..before.len())
        .filter(|&page| after[page] < before[page])
        .collect()
}

#[test]
fn compaction_serves_pages_in_the_order_they_were_dirtied() {
    let mut world = three_domain_world();
    let mut pages = [
        three_of(&mut world, SemanticDomain::Spatial, Position(1)),
        three_of(&mut world, SemanticDomain::Spatial, Velocity(1)),
        three_of(
            &mut world,
            SemanticDomain::Spatial,
            (Position(1), Velocity(1)),
        ),
        three_of(&mut world, SemanticDomain::Render, RenderId(1)),
        three_of(&mut world, SemanticDomain::Render, RenderTag),
        three_of(&mut world, SemanticDomain::Render, (RenderId(1), RenderTag)),
        three_of(&mut world, SemanticDomain::Audio, Chime(1)),
        three_of(&mut world, SemanticDomain::Audio, Hush),
        three_of(&mut world, SemanticDomain::Audio, (Chime(1), Hush)),
    ];
    // Neither the order the pages were made in nor its reverse.
    pages.swap(0, 5);
    pages.swap(1, 7);
    pages.swap(2, 4);
    // Giving up a domain stored alone leaves the row behind and touches no other page.
    let dirty = |world: &mut World, page: usize, entity: usize| -> usize {
        let (domain, entities) = pages[page];
        let left = give_up(world, entities[entity], domain).expect("holds the domain");
        left.page_id as usize
    };

    let mut expected: Vec<usize> = (0..9).map(|page| dirty(&mut world, page, 0)).collect();
    // A page waiting keeps its place when it gains another dead row.
    dirty(&mut world, 3, 1);
    dirty(&mut world, 0, 1);

    assert_eq!(compact_one(&mut world), vec![expected.remove(0)]);
    // Once served, it waits behind the others.
    expected.push(dirty(&mut world, 0, 2));

    for (turn, page) in expected.into_iter().enumerate() {
        assert_eq!(compact_one(&mut world), vec![page], "turn {turn}");
    }
    assert_eq!(world.run_compaction(1), 0, "no page waits any more");
}

/// Fails if the compaction queue, the free slots or the index of pages by component
/// disagree with the pages.
fn assert_pages_are_known_as_they_are(world: &World, context: &str) {
    let storage = &world.storage;
    let mut queued: Vec<usize> = storage.dirty_pages.iter().map(|&id| id as usize).collect();
    queued.sort_unstable();
    assert_eq!(
        queued,
        pages_with_orphans(world),
        "{context}: every page with a dead row waits once for compaction, and no other"
    );
    for (page_id, page) in storage.pages.iter().enumerate() {
        let page_id = page_id as u32;
        let free = storage.free_pages.contains(&page_id);
        assert!(
            !free || page.row_count() == 0,
            "{context}: page {page_id} is free and holds rows"
        );
        for key in &page.keys {
            let mut naming = storage.pages_naming_all(std::slice::from_ref(key));
            assert_eq!(
                naming.any(|(id, _)| id == page_id),
                !free,
                "{context}: page {page_id} is found by {key:?} while it is in use"
            );
        }
    }
}

/// Runs one random step a tool or a script takes on a scene, and returns what it was.
///
/// `declared` is a component of no field, declared while the engine runs.
fn scene_step(world: &mut World, declared: ComponentKey, rng: &mut Rng) -> &'static str {
    let live: Vec<EntityId> = world.iter_entities().collect();
    let operation = rng.below(14);
    if operation < 3 || live.is_empty() {
        match rng.below(4) {
            0 => world.spawn(()),
            1 => world.spawn(Light::default()),
            2 => world.spawn((Transform::identity(), Light::default(), AudioListener)),
            _ => world.spawn((Transform::identity(), Name::new("named"))),
        };
        return "spawn";
    }
    let entity = live[rng.below(live.len())];
    match operation {
        3 | 4 => {
            if !world.remove_component_by_key(entity, declared) {
                world
                    .add_runtime_component(entity, declared, &ScriptValue::Unit)
                    .expect("the entity does not hold it");
            }
            "toggle the declared component"
        }
        5 | 6 => {
            let domain = SemanticDomain::ALL[rng.below(SemanticDomain::COUNT)];
            world
                .move_component_domain(declared, domain)
                .expect("a declared component");
            "move the declared component's domain"
        }
        7 => {
            let _ = world.remove_component_domain::<Light>(entity);
            "give up Render"
        }
        8 => {
            let parent = live[rng.below(live.len())];
            let _ = world.set_parent(entity, (parent != entity).then_some(parent));
            "set a parent"
        }
        9 => {
            world.despawn_subtree(entity);
            "despawn a subtree"
        }
        10 if live.len() < 40 => {
            let copied = capture_subtree(world, entity).expect("the subtree is captured");
            apply(world, &copied, Identity::Fresh).expect("the copy is brought in");
            "copy a subtree"
        }
        11 if live.len() < 40 => {
            // The world moves on between the load's preparation and its commit.
            let scene = capture_world(world).expect("the world is captured");
            let load = prepare(world, scene).expect("the load is prepared");
            world.despawn(entity);
            load.commit(world, Identity::Keep);
            "commit a load"
        }
        12 => {
            let scene = capture_world(world).expect("the world is captured");
            let load = prepare(world, scene).expect("the load is prepared");
            load.abandon(world);
            "abandon a load"
        }
        _ => {
            world.run_compaction(1);
            "compact one page"
        }
    }
}

#[test]
fn pages_are_known_as_they_are_across_loads_copies_and_domain_moves() {
    for seed in 1..=8 {
        let mut rng = Rng::new(seed);
        let mut world = World::new();
        let declared = declare(&mut world, "Marked", SemanticDomain::Spatial, Vec::new());
        for step in 0..200 {
            let done = scene_step(&mut world, declared, &mut rng);
            let context = format!("seed {seed}, step {step}, {done}");
            let live: Vec<EntityId> = world.iter_entities().collect();
            assert_clean_pages_are_live(&world, &context);
            assert_located_where_it_has_components(&world, &live, &context);
            assert_pages_are_known_as_they_are(&world, &context);
        }
    }
}

/// A component whose next drop panics once, when armed.
#[derive(Debug, Clone)]
struct PanicsOnDrop(Arc<AtomicBool>);
impl Component for PanicsOnDrop {}
impl Drop for PanicsOnDrop {
    fn drop(&mut self) {
        if self.0.swap(false, Ordering::Relaxed) {
            panic!("an armed `PanicsOnDrop` is dropped");
        }
    }
}

#[test]
fn a_compaction_that_unwinds_brings_no_dead_row_back() {
    let mut world = three_domain_world();
    world.register_component::<PanicsOnDrop>(SemanticDomain::Spatial);
    let armed = Arc::new(AtomicBool::new(false));
    let mut entities: Vec<EntityId> = (0..4)
        .map(|_| world.spawn(PanicsOnDrop(Arc::clone(&armed))))
        .collect();
    for &entity in &entities {
        world
            .add_component(entity, Position(1))
            .expect("no Position");
    }

    armed.store(true, Ordering::Relaxed);
    let unwound = catch_unwind(AssertUnwindSafe(|| world.run_compaction(1)));
    assert!(unwound.is_err(), "dropping the first dead row unwinds");

    let found = catch_unwind(AssertUnwindSafe(|| {
        let items = world.query::<(EntityId, &PanicsOnDrop)>();
        items.map(|(entity, _)| entity).collect::<Vec<_>>()
    }));
    let mut found = found.expect("the page still holds dead rows, and still says so");
    found.sort_by_key(|entity| entity.index);
    entities.sort_by_key(|entity| entity.index);
    assert_eq!(found, entities, "each entity once");
}
