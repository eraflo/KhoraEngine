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

//! A marker, a component with nothing in it, is a mark on its entity's row: putting it on
//! or taking it off moves no row, and everything else is as for any component.
//!
//! See the book: concepts/ecs.md, "The storage model".

use std::cell::Cell;
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::script::{ComponentName, FrameComponents, ScriptValue};

use super::clean_pages::{has_bit, location, pages_with_orphans, three_domain_world, Chime};
use super::page_ticks::{page_of, ticks};
use super::query_driver::{id, sorted, walk_of};
use super::runtime_components::{declare, field, layout, patch, read, write};
use super::tick_invariants::Rng;
use super::{total_rows, Position, RenderId, RenderTag, Velocity};
use crate::ecs::query::{ReadOnlyWorldQuery, Without};
use crate::ecs::{
    AddComponentError, Changed, Component, ComponentKey, FieldKind, LossCause, PageIndex,
    RemoveComponentError, RowError, SemanticDomain, Tick, World,
};

/// A `Spatial` marker, watched in [`marked_world`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Selected;
impl Component for Selected {}

/// A second `Spatial` marker, watched too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Asleep;
impl Component for Asleep {}

/// [`three_domain_world`] with two markers in `Spatial`; `RenderTag`, in `Render`, is one
/// nobody watches.
fn marked_world() -> World {
    let mut world = three_domain_world();
    world.register_component::<Selected>(SemanticDomain::Spatial);
    world.register_component::<Asleep>(SemanticDomain::Spatial);
    for key in [
        ComponentKey::of::<Position>(),
        ComponentKey::of::<Selected>(),
        ComponentKey::of::<Asleep>(),
    ] {
        world.observe(key);
    }
    world
}

/// Where every row is and what waits for compaction: what putting a marker on or taking it
/// off leaves as it was.
#[derive(Debug, PartialEq)]
struct Placement {
    /// The order version, the rows and the orphan flag of each page.
    pages: Vec<(u64, Vec<EntityId>, bool)>,
    /// The pages waiting for compaction.
    waiting: Vec<u32>,
    /// The row of each live entity in each domain.
    rows: Vec<(EntityId, [Option<PageIndex>; SemanticDomain::COUNT])>,
}

fn placement(world: &World) -> Placement {
    let pages = world.storage.pages.iter();
    Placement {
        pages: pages
            .map(|page| (page.order(), page.entities.clone(), page.has_orphans))
            .collect(),
        waiting: world.storage.dirty_pages.iter().copied().collect(),
        rows: world
            .iter_entities()
            .map(|entity| {
                let rows = SemanticDomain::ALL.map(|domain| location(world, entity, domain));
                (entity, rows)
            })
            .collect(),
    }
}

/// Every domain's epoch, in `SemanticDomain::ALL` order.
fn epochs(world: &World) -> [u64; SemanticDomain::COUNT] {
    SemanticDomain::ALL.map(|domain| world.domain_epoch(domain))
}

/// Runs `change` in a run of its own; fails unless it moves no row and raises the epoch of
/// `domain` alone.
fn assert_moves_no_row(
    world: &mut World,
    domain: SemanticDomain,
    what: &str,
    change: impl FnOnce(&mut World),
) {
    world.end_run();
    let (placed, before) = (placement(world), epochs(world));
    change(world);
    assert_eq!(placement(world), placed, "{what}: where the rows are");
    for (other, (after, before)) in SemanticDomain::ALL
        .into_iter()
        .zip(epochs(world).into_iter().zip(before))
    {
        if other == domain {
            assert!(after > before, "{what}: the epoch of {other:?} rises");
        } else {
            assert_eq!(after, before, "{what}: the epoch of {other:?}");
        }
    }
}

/// Fails unless `entities` all have their row of `domain` on one page.
fn assert_on_one_page(world: &World, entities: &[EntityId], domain: SemanticDomain) {
    let page = |entity: &EntityId| location(world, *entity, domain).map(|at| at.page_id);
    let first = page(&entities[0]);
    assert!(first.is_some(), "{:?} has a row", entities[0]);
    for entity in entities {
        assert_eq!(page(entity), first, "markers choose no page: {entity:?}");
    }
}

/// `entities`, by index.
fn ordered(entities: impl IntoIterator<Item = EntityId>) -> Vec<EntityId> {
    let mut entities: Vec<EntityId> = entities.into_iter().collect();
    entities.sort_by_key(|entity| entity.index);
    entities
}

/// The entities `(EntityId, T)` yields, by index.
fn holding<T: Component>(world: &World) -> Vec<EntityId> {
    ordered(world.query::<(EntityId, &T)>().map(|(entity, _)| entity))
}

/// Compacts until no page waits.
fn compact(world: &mut World) {
    while world.run_compaction(4) > 0 {}
}

// --- where a marker is kept ---

#[test]
fn putting_a_marker_on_and_off_moves_no_row() {
    let mut world = marked_world();
    let entities = [1, 2, 3].map(|n| world.spawn((Position(n), RenderId(n), Chime(n))));
    let subject = entities[1];
    let written = |world: &World| {
        let (page, _) = page_of(world, subject, SemanticDomain::Spatial);
        ticks(page, ComponentKey::of::<Position>()).clone()
    };
    let before = written(&world);
    let (spatial, render) = (SemanticDomain::Spatial, SemanticDomain::Render);

    assert_moves_no_row(&mut world, spatial, "the first on", |world| {
        assert!(world.add_component(subject, Selected).is_ok());
    });
    assert_moves_no_row(&mut world, spatial, "a second on", |world| {
        assert_eq!(world.add_component(subject, Asleep), Ok(None));
    });
    assert_moves_no_row(&mut world, render, "one of another domain on", |world| {
        assert_eq!(world.add_component(subject, RenderTag), Ok(None));
    });
    assert_eq!(world.get::<Selected>(subject), Some(&Selected));
    assert_eq!(world.get::<Asleep>(subject), Some(&Asleep));
    assert_eq!(world.get::<RenderTag>(subject), Some(&RenderTag));

    assert_moves_no_row(&mut world, spatial, "the first off", |world| {
        assert_eq!(world.remove_component::<Selected>(subject), Ok(None));
    });
    assert_eq!(world.get::<Selected>(subject), None);
    assert_eq!(world.get::<Asleep>(subject), Some(&Asleep), "it stays");
    assert_moves_no_row(&mut world, spatial, "the second off", |world| {
        assert_eq!(world.remove_component::<Asleep>(subject), Ok(None));
    });
    assert_moves_no_row(&mut world, render, "the last off", |world| {
        assert_eq!(world.remove_component::<RenderTag>(subject), Ok(None));
    });

    assert_eq!(written(&world), before, "no component beside it is written");
    for (entity, n) in entities.into_iter().zip(1..) {
        assert_eq!(world.get::<Position>(entity), Some(&Position(n)));
        assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(n)));
        assert_eq!(world.get::<Chime>(entity), Some(&Chime(n)));
        assert_eq!(world.get::<Selected>(entity), None);
    }
}

#[test]
fn entities_with_different_markers_share_a_page_that_names_none() {
    let mut world = marked_world();
    let bare = world.spawn(Position(0));
    let selected = world.spawn((Position(1), Selected));
    let both = world.spawn((Asleep, Position(2), Selected));
    let given = world.spawn(Position(3));
    world.add_component(given, Asleep).expect("new");

    let entities = vec![bare, selected, both, given];
    assert_eq!(world.storage.pages.len(), 1, "one page for the four");
    let page = &world.storage.pages[0];
    let position = ComponentKey::of::<Position>();
    assert_eq!(page.entities, entities);
    assert_eq!(page.keys, vec![position], "its signature is its data");
    assert_eq!(page.columns.keys().collect::<Vec<_>>(), vec![&position]);
    let marks: Vec<(bool, bool)> = entities
        .iter()
        .map(|&e| (world.get::<Selected>(e), world.get::<Asleep>(e)))
        .map(|(selected, asleep)| (selected.is_some(), asleep.is_some()))
        .collect();
    let expected = vec![(false, false), (true, false), (true, true), (false, true)];
    assert_eq!(marks, expected);
}

/// A page answers for its markers with itself and a key, its `World` gone.
#[test]
fn a_page_says_which_of_its_rows_hold_a_component() {
    let mut world = marked_world();
    let first = world.spawn((Position(0), Selected));
    world.spawn(Position(1));
    world.spawn((Position(2), Asleep));
    let page_id = location(&world, first, SemanticDomain::Spatial)
        .expect("holds a Position")
        .page_id as usize;
    let rows = |world: &World, key: ComponentKey| -> Vec<bool> {
        let page = &world.storage.pages[page_id];
        (0..page.row_count())
            .map(|row| page.holds(key, row))
            .collect()
    };

    let (selected, asleep) = (ComponentKey::of::<Selected>(), ComponentKey::of::<Asleep>());
    assert_eq!(rows(&world, selected), vec![true, false, false]);
    assert_eq!(rows(&world, asleep), vec![false, false, true]);
    assert_eq!(rows(&world, ComponentKey::of::<Position>()), vec![true; 3]);
    assert_eq!(rows(&world, ComponentKey::of::<Velocity>()), vec![false; 3]);
    assert_eq!(rows(&world, ComponentKey::named("Never")), vec![false; 3]);

    // The last row takes the place of the first, with its marks.
    assert!(world.despawn(first));
    let page = world.storage.pages.swap_remove(page_id);
    drop(world);
    assert_eq!([0, 1].map(|row| page.holds(asleep, row)), [true, false]);
    assert_eq!([0, 1].map(|row| page.holds(selected, row)), [false, false]);
}

#[test]
fn a_script_like_churn_leaves_nothing_to_compact() {
    let mut world = marked_world();
    let entities: Vec<EntityId> = (0..100)
        .map(|n| world.spawn((Position(n), Velocity(n))))
        .collect();
    let pages = world.storage.pages.len();

    for round in 0..100 {
        for &entity in &entities {
            world.add_component(entity, Selected).expect("taken off");
        }
        assert_eq!(world.query::<&Selected>().count(), 100, "round {round}");
        for &entity in &entities {
            world.remove_component::<Selected>(entity).expect("put on");
        }
        assert_eq!(world.query::<&Selected>().count(), 0, "round {round}");
        assert_eq!(world.run_compaction(usize::MAX), 0, "round {round}");
        world.end_run();
    }
    assert_eq!(world.storage.pages.len(), pages, "no page was made");
    assert_eq!(total_rows(&world), 100);
}

// --- one entity ---

#[test]
fn a_marker_is_read_like_any_component() {
    let mut world = marked_world();
    let bare = world.spawn(RenderId(1));
    let tagged = world.spawn((RenderId(2), RenderTag));
    let render = SemanticDomain::Render;
    assert_on_one_page(&world, &[bare, tagged], render);
    let key = ComponentKey::of::<RenderTag>();

    assert_eq!(world.get::<RenderTag>(tagged), Some(&RenderTag));
    assert_eq!(world.get::<RenderTag>(bare), None);
    assert_eq!(world.clone_component::<RenderTag>(tagged), Some(RenderTag));
    assert_eq!(world.clone_component::<RenderTag>(bare), None);
    let row = world.row(tagged, key).expect("it holds one");
    assert_eq!(row.key(), key);
    assert_eq!(row.field(0), None, "there is nothing in it");
    assert!(world.row(bare, key).is_none());
    let row = world.row_mut(tagged, key).expect("it holds one");
    assert_eq!(row.field(0), None);
    assert!(world.row_mut(bare, key).is_none());

    // Written, though there is nothing to write: handing it out is no write.
    world.end_run();
    let before = world.domain_epoch(render);
    assert!(world.get_mut::<RenderTag>(tagged).is_some());
    assert!(world.get_mut::<RenderTag>(bare).is_none());
    assert_eq!(world.domain_epoch(render), before);
    *world.get_mut::<RenderTag>(tagged).expect("held") = RenderTag;
    let written = world.domain_epoch(render);
    assert!(written > before, "a write through the guard");
    world.end_run();
    assert!(!world.set_component(bare, RenderTag));
    assert_eq!(world.domain_epoch(render), written);
    assert!(world.set_component(tagged, RenderTag));
    assert!(world.domain_epoch(render) > written, "a write by value");
    assert_eq!(world.get::<RenderTag>(bare), None, "a write is no addition");

    let alone = world.spawn(RenderTag);
    let held = |world: &mut World, ids| {
        let guards = world.get_many_mut::<RenderTag, 2>(ids);
        guards.map(|guard| guard.is_some())
    };
    assert_eq!(held(&mut world, [tagged, alone]), [true, true]);
    assert_eq!(held(&mut world, [bare, tagged]), [false, true]);
    assert_eq!(held(&mut world, [tagged, tagged]), [false, false]);

    assert_eq!(ordered(world.holders(key)), vec![tagged, alone]);
    let page = location(&world, tagged, render).expect("a row").page_id;
    assert_eq!(world.page_holders(key, page as usize), vec![tagged]);
    let projected = world.project_components(&[ComponentName::new("RenderTag")]);
    let tags = projected.component("RenderTag").expect("projected");
    assert_eq!(tags.holders(), 2);
    assert_eq!(
        [bare, tagged, alone].map(|entity| tags.has(entity)),
        [false, true, true]
    );
}

#[test]
fn adding_a_held_marker_or_removing_an_absent_one_is_refused() {
    /// A marker no world registers.
    #[derive(Debug, Clone, Copy)]
    struct Unregistered;
    impl Component for Unregistered {}

    let mut world = marked_world();
    let bare = world.spawn(Position(1));
    let selected = world.spawn((Position(2), Selected));
    let elsewhere = world.spawn(RenderId(3));
    let dead = world.spawn((Position(4), Selected));
    assert!(world.despawn(dead));
    assert_on_one_page(&world, &[bare, selected], SemanticDomain::Spatial);
    world.end_run();
    let (placed, before) = (placement(&world), epochs(&world));

    assert_eq!(
        world.add_component(selected, Selected),
        Err(AddComponentError::ComponentAlreadyExists)
    );
    assert_eq!(
        world.add_component(dead, Selected),
        Err(AddComponentError::EntityNotFound)
    );
    assert_eq!(
        world.add_component(bare, Unregistered),
        Err(AddComponentError::ComponentNotRegistered)
    );
    for lacking in [bare, elsewhere] {
        assert_eq!(
            world.remove_component::<Selected>(lacking),
            Err(RemoveComponentError::ComponentNotPresent)
        );
        assert!(!world.remove_component_by_key(lacking, ComponentKey::of::<Selected>()));
    }
    assert_eq!(
        world.remove_component::<Selected>(dead),
        Err(RemoveComponentError::EntityNotFound)
    );
    assert_eq!(
        world.remove_component::<Unregistered>(bare),
        Err(RemoveComponentError::ComponentNotRegistered)
    );

    assert_eq!(placement(&world), placed);
    assert_eq!(epochs(&world), before, "a change refused is no change");
    assert_eq!(holding::<Selected>(&world), vec![selected]);
}

#[test]
fn an_entity_with_only_markers_has_one_row() {
    let spatial = SemanticDomain::Spatial;
    let mut world = marked_world();
    let born = world.spawn((Selected, Asleep));
    let given = world.spawn(());
    assert_eq!(world.add_component(given, Selected), Ok(None));
    assert_eq!(world.add_component(given, Asleep), Ok(None));
    assert_eq!(total_rows(&world), 2, "one row each, whatever they hold");
    assert_on_one_page(&world, &[born, given], spatial);
    let names_nothing = |world: &World| page_of(world, given, spatial).0.keys.is_empty();
    assert!(names_nothing(&world), "it holds no data");
    assert!(has_bit(&world, given, spatial));
    assert_eq!(holding::<Selected>(&world), vec![born, given]);
    assert_eq!(ordered(world.query::<EntityId>()), vec![born, given]);
    assert_eq!(
        world
            .query::<(&Selected, &Asleep, Without<Position>)>()
            .count(),
        2
    );

    assert_eq!(world.remove_component::<Asleep>(given), Ok(None));
    assert_eq!(holding::<Asleep>(&world), vec![born]);

    // Data comes and goes; the marker stays.
    let row = location(&world, given, spatial);
    assert_eq!(world.add_component(given, Position(1)), Ok(row));
    assert_eq!(world.get::<Selected>(given), Some(&Selected));
    assert_eq!(world.get::<Asleep>(given), None);
    let row = location(&world, given, spatial);
    assert_eq!(world.remove_component::<Position>(given), Ok(row));
    assert_eq!(world.get::<Position>(given), None);
    assert_eq!(world.get::<Selected>(given), Some(&Selected));
    assert!(names_nothing(&world), "it holds no data again");
    assert_eq!(holding::<Selected>(&world), vec![born, given]);

    // Its last one off, it leaves the domain and lives on.
    assert!(world.remove_component::<Selected>(given).is_ok());
    assert_eq!(location(&world, given, spatial), None);
    assert!(!has_bit(&world, given, spatial));
    assert!(world.contains(given));
    assert_eq!(holding::<Selected>(&world), vec![born]);
    compact(&mut world);
    assert_eq!(total_rows(&world), 1);

    // Given up, a domain takes the markers with the data.
    world.add_component(born, Position(2)).expect("new");
    assert!(world.remove_component_domain::<Selected>(born).is_some());
    assert_eq!(world.get::<Position>(born), None);
    assert_eq!(world.get::<Selected>(born), None);
    assert_eq!(world.get::<Asleep>(born), None);
    compact(&mut world);
    assert_eq!(total_rows(&world), 0);
    assert_eq!(ordered(world.query::<EntityId>()), vec![born, given]);
}

// --- rows that move ---

/// An entity, its number, and the tick each of its markers was put on at.
#[derive(Debug, Clone, Copy)]
struct Marked {
    entity: EntityId,
    number: i32,
    selected: Option<Tick>,
    asleep: Option<Tick>,
}

/// Fails unless each of `marked` holds its number and exactly its markers, at their ticks.
fn assert_marks_kept(world: &World, marked: &[Marked], what: &str) {
    for one in marked {
        let entity = one.entity;
        assert_eq!(
            world.get::<Position>(entity),
            Some(&Position(one.number)),
            "{what}"
        );
        let tick = |held: bool, key| held.then(|| world.carried_tick(entity, key));
        let selected = world.get::<Selected>(entity).is_some();
        let asleep = world.get::<Asleep>(entity).is_some();
        assert_eq!(
            (
                tick(selected, ComponentKey::of::<Selected>()),
                tick(asleep, ComponentKey::of::<Asleep>()),
            ),
            (one.selected, one.asleep),
            "{what}: the markers of entity {}, and when they were put on",
            one.number
        );
    }
}

#[test]
fn a_row_keeps_its_markers_when_it_moves() {
    let mut world = marked_world();
    let mut marked: Vec<Marked> = (0..12)
        .map(|number| Marked {
            entity: world.spawn(Position(number)),
            number,
            selected: None,
            asleep: None,
        })
        .collect();
    // Every set of markers three times, each marker put on in a run of its own.
    for one in &mut marked {
        if one.number & 1 != 0 {
            world.end_run();
            world.add_component(one.entity, Selected).expect("new");
            one.selected = Some(world.current_tick());
        }
        if one.number & 2 != 0 {
            world.end_run();
            world.add_component(one.entity, Asleep).expect("new");
            one.asleep = Some(world.current_tick());
        }
    }
    world.end_run();
    let entities: Vec<EntityId> = marked.iter().map(|one| one.entity).collect();
    assert_on_one_page(&world, &entities, SemanticDomain::Spatial);
    assert_marks_kept(&world, &marked, "put on");

    for &entity in &entities[2..8] {
        world.add_component(entity, Velocity(1)).expect("new");
    }
    assert_marks_kept(&world, &marked, "data added");
    for &entity in &entities[4..6] {
        world.remove_component::<Velocity>(entity).expect("held");
    }
    assert_marks_kept(&world, &marked, "data removed");

    // Each despawn moves the last row of a page into the place it leaves.
    for gone in [6, 3, 0] {
        assert!(world.despawn(marked.remove(gone).entity));
        assert_marks_kept(&world, &marked, "a neighbour despawned");
    }
    compact(&mut world);
    assert_marks_kept(&world, &marked, "compacted");
    assert_eq!(total_rows(&world), marked.len());
}

#[test]
fn a_new_row_takes_no_marker_from_the_one_it_replaces() {
    let mut world = marked_world();
    let gone = world.spawn((Position(1), Selected));
    assert!(world.despawn(gone));
    let next = world.spawn(Position(2));
    assert_eq!(world.get::<Selected>(next), None, "a row in its place");
    assert_eq!(holding::<Selected>(&world), Vec::new());

    // A slot emptied by compaction serves another signature.
    let moved = world.spawn((RenderId(3), RenderTag));
    let slot = location(&world, moved, SemanticDomain::Render).map(|at| at.page_id);
    assert!(world.remove_component_domain::<RenderId>(moved).is_some());
    compact(&mut world);
    let chime = world.spawn(Chime(4));
    assert_eq!(
        location(&world, chime, SemanticDomain::Audio).map(|at| at.page_id),
        slot,
        "the freed slot is reused"
    );
    assert_eq!(world.get::<RenderTag>(chime), None);
    assert_eq!(world.query::<&RenderTag>().count(), 0);
    let tagged = world.spawn((RenderId(5), RenderTag));
    let bare = world.spawn(RenderId(6));
    assert_on_one_page(&world, &[tagged, bare], SemanticDomain::Render);
    assert_eq!(holding::<RenderTag>(&world), vec![tagged]);
}

// --- queries ---

/// What an entity of [`MarkedChurn`] holds: a value, or the tick a marker was last written at.
#[derive(Debug, Default, Clone, Copy)]
struct Held {
    position: Option<i32>,
    velocity: Option<i32>,
    render: Option<i32>,
    selected: Option<u64>,
    asleep: Option<u64>,
    tagged: Option<u64>,
}

/// Gives `entity` the component `value`, noted as `note`, or takes off the one it holds.
fn toggle<C: Component, N>(
    world: &mut World,
    entity: EntityId,
    held: &mut Option<N>,
    value: C,
    note: N,
) {
    if held.take().is_some() {
        world.remove_component::<C>(entity).expect("held");
    } else {
        world.add_component(entity, value).expect("not held");
        *held = Some(note);
    }
}

/// Random changes of markers and data over a world, and what each entity should hold.
struct MarkedChurn {
    world: World,
    live: Vec<(EntityId, Held)>,
    rng: Rng,
    /// How many markers were put on a row or taken off one that stays.
    flips: usize,
}

impl MarkedChurn {
    fn new(seed: u64) -> Self {
        Self {
            world: marked_world(),
            live: Vec::new(),
            rng: Rng::new(seed),
            flips: 0,
        }
    }

    /// Runs one random operation and returns what it was.
    fn step(&mut self, value: i32) -> &'static str {
        let now = self.world.current_tick().0;
        let operation = self.rng.below(20);
        if operation < 3 || self.live.is_empty() {
            self.spawn(value, now);
            return "spawn";
        }
        let at = self.rng.below(self.live.len());
        let Self {
            world, live, rng, ..
        } = self;
        let (entity, held) = &mut live[at];
        let entity = *entity;
        match operation {
            3..=8 => {
                let placed = placement(world);
                let has_data = held.position.or(held.velocity).is_some();
                let stays = match operation {
                    3 | 4 => {
                        toggle(world, entity, &mut held.selected, Selected, now);
                        has_data || held.asleep.is_some()
                    }
                    5 | 6 => {
                        toggle(world, entity, &mut held.asleep, Asleep, now);
                        has_data || held.selected.is_some()
                    }
                    _ => {
                        toggle(world, entity, &mut held.tagged, RenderTag, now);
                        held.render.is_some()
                    }
                };
                if stays {
                    self.flips += 1;
                    assert_eq!(placement(&self.world), placed, "a marker moves no row");
                }
                "toggle a marker"
            }
            9 | 10 => {
                toggle(world, entity, &mut held.position, Position(value), value);
                "toggle a Position"
            }
            11 => {
                toggle(world, entity, &mut held.velocity, Velocity(value), value);
                "toggle a Velocity"
            }
            12 => {
                toggle(world, entity, &mut held.render, RenderId(value), value);
                "toggle a RenderId"
            }
            13 => {
                assert_eq!(
                    world.set_component(entity, Selected),
                    held.selected.is_some()
                );
                held.selected = held.selected.map(|_| now);
                "write a marker by value"
            }
            14 => {
                for (entity, mut selected) in world.query_mut::<(EntityId, &mut Selected)>() {
                    if rng.below(3) == 0 {
                        *selected = Selected;
                        let (_, held) = live
                            .iter_mut()
                            .find(|(known, _)| *known == entity)
                            .expect("a live entity");
                        held.selected = Some(now);
                    }
                }
                "write markers through a query"
            }
            15 => {
                live.swap_remove(at);
                assert!(world.despawn(entity));
                "despawn"
            }
            16 => {
                world.run_compaction(1);
                "compact one page"
            }
            _ => {
                world.end_run();
                "end a run"
            }
        }
    }

    fn spawn(&mut self, value: i32, now: u64) {
        let world = &mut self.world;
        let none = Held::default();
        let (position, selected) = (Some(value), Some(now));
        let spawned = match self.rng.below(5) {
            0 => (world.spawn(Position(value)), Held { position, ..none }),
            1 => (
                world.spawn((Position(value), Selected)),
                Held {
                    position,
                    selected,
                    ..none
                },
            ),
            2 => (
                world.spawn((Selected, Asleep)),
                Held {
                    selected,
                    asleep: Some(now),
                    ..none
                },
            ),
            3 => (
                world.spawn((RenderId(value), RenderTag)),
                Held {
                    render: Some(value),
                    tagged: Some(now),
                    ..none
                },
            ),
            _ => (
                world.spawn((
                    RenderTag,
                    Position(value),
                    Selected,
                    RenderId(value),
                    Velocity(value),
                )),
                Held {
                    position,
                    velocity: Some(value),
                    render: Some(value),
                    selected,
                    tagged: Some(now),
                    ..none
                },
            ),
        };
        self.live.push(spawned);
    }

    /// Fails unless the query `Q`, over what was written after `since`, yields what
    /// `expected` says of each entity.
    fn assert_yields<Q: ReadOnlyWorldQuery, T: Ord + std::fmt::Debug>(
        &mut self,
        since: Tick,
        read: impl for<'a> Fn(Q::Item<'a>) -> (EntityId, T),
        expected: impl Fn(&Held) -> Option<T>,
        context: &str,
    ) {
        let expected = sorted(
            self.live
                .iter()
                .filter_map(|(entity, held)| Some((id(*entity), expected(held)?))),
        );
        let query = std::any::type_name::<Q>();
        let shared = self.world.query::<Q>().since(since);
        let shared = sorted(shared.map(&read).map(|(e, item)| (id(e), item)));
        assert_eq!(shared, expected, "{context}: `query::<{query}>`");
        let exclusive = self.world.query_mut::<Q>().since(since);
        let exclusive = sorted(exclusive.map(&read).map(|(e, item)| (id(e), item)));
        assert_eq!(exclusive, expected, "{context}: `query_mut::<{query}>`");
    }

    /// Checks every kind of term over a marker, alone and beside data and other markers.
    fn check(&mut self, context: &str) {
        let any = Tick(0);
        self.assert_yields::<(EntityId, &Selected), _>(
            any,
            |(e, _)| (e, ()),
            |held| held.selected.map(|_| ()),
            context,
        );
        self.assert_yields::<(EntityId, &Selected, &Position), _>(
            any,
            |(e, _, p)| (e, p.0),
            |held| held.selected.and(held.position),
            context,
        );
        self.assert_yields::<(EntityId, &RenderTag, &Position), _>(
            any,
            |(e, _, p)| (e, p.0),
            |held| held.tagged.and(held.position),
            context,
        );
        self.assert_yields::<(EntityId, &Selected, &RenderTag, Without<Asleep>), _>(
            any,
            |(e, ..)| (e, ()),
            |held| {
                (held.asleep.is_none() && held.selected.and(held.tagged).is_some()).then_some(())
            },
            context,
        );
        self.assert_yields::<(EntityId, &Position, Option<&Selected>, Option<&RenderTag>), _>(
            any,
            |(e, p, s, t)| (e, (p.0, s.is_some(), t.is_some())),
            |held| {
                Some((
                    held.position?,
                    held.selected.is_some(),
                    held.tagged.is_some(),
                ))
            },
            context,
        );
        self.assert_yields::<(EntityId, &Position, Option<&Asleep>), _>(
            any,
            |(e, p, a)| (e, (p.0, a.is_some())),
            |held| Some((held.position?, held.asleep.is_some())),
            context,
        );
        self.assert_yields::<(EntityId, &Position, Without<Selected>), _>(
            any,
            |(e, p, _)| (e, p.0),
            |held| held.position.filter(|_| held.selected.is_none()),
            context,
        );
        self.assert_yields::<(EntityId, &Position, Without<RenderTag>), _>(
            any,
            |(e, p, _)| (e, p.0),
            |held| held.position.filter(|_| held.tagged.is_none()),
            context,
        );
        self.assert_yields::<(EntityId, &Position, &RenderId, Without<Selected>), _>(
            any,
            |(e, p, r, _)| (e, (p.0, r.0)),
            |held| {
                let both = (held.position?, held.render?);
                held.selected.is_none().then_some(both)
            },
            context,
        );
        self.assert_yields::<(EntityId, &Selected, Without<Position>), _>(
            any,
            |(e, ..)| (e, ()),
            |held| (held.selected.is_some() && held.position.is_none()).then_some(()),
            context,
        );
        self.assert_yields::<(EntityId, Without<Selected>, Option<&RenderTag>), _>(
            any,
            |(e, _, t)| (e, t.is_some()),
            |held| held.selected.is_none().then_some(held.tagged.is_some()),
            context,
        );
        self.check_changed(context);
    }

    /// Checks `Changed` over a marker since a random tick, exact as the marker is watched.
    fn check_changed(&mut self, context: &str) {
        let now = self.world.current_tick().0;
        let since = self.rng.below(now as usize + 1) as u64;
        let changed = |marker: Option<u64>| marker.filter(|last| *last > since).map(|_| ());
        let since = Tick(since);
        self.assert_yields::<(EntityId, Changed<Selected>), _>(
            since,
            |(e, ())| (e, ()),
            |held| changed(held.selected),
            context,
        );
        self.assert_yields::<(EntityId, Changed<Selected>, &Position), _>(
            since,
            |(e, (), p)| (e, p.0),
            |held| changed(held.selected).and(held.position),
            context,
        );
        self.assert_yields::<(EntityId, Changed<Selected>, &RenderId), _>(
            since,
            |(e, (), r)| (e, r.0),
            |held| changed(held.selected).and(held.render),
            context,
        );
        self.assert_yields::<(EntityId, Changed<Asleep>, Option<&RenderTag>), _>(
            since,
            |(e, (), t)| (e, t.is_some()),
            |held| changed(held.asleep).map(|()| held.tagged.is_some()),
            context,
        );
    }
}

#[test]
fn queries_over_markers_match_a_model() {
    let (mut flips, mut with_orphans) = (0, 0);
    for seed in 1..=8 {
        let mut churn = MarkedChurn::new(seed);
        for step in 0..200 {
            let done = churn.step(step);
            churn.check(&format!("seed {seed}, step {step}, {done}"));
            with_orphans += usize::from(!pages_with_orphans(&churn.world).is_empty());
        }
        flips += churn.flips;
    }
    assert!(
        flips > 100,
        "{flips} markers put on or off a row that stays"
    );
    assert!(with_orphans > 200, "{with_orphans} steps with orphans");
}

#[test]
fn a_changed_marker_is_seen_once() {
    type Change = (&'static str, fn(&mut World, EntityId), bool);
    let changes: [Change; 8] = [
        (
            "put on",
            |world, entity| {
                world.add_component(entity, Selected).expect("bare");
            },
            true,
        ),
        (
            "moved by data added",
            |world, entity| {
                world.add_component(entity, Velocity(1)).expect("new");
            },
            false,
        ),
        (
            "moved by data removed",
            |world, entity| {
                world.remove_component::<Velocity>(entity).expect("held");
            },
            false,
        ),
        ("compacted", |world, _| compact(world), false),
        (
            "off then on",
            |world, entity| {
                world.remove_component::<Selected>(entity).expect("held");
                world.add_component(entity, Selected).expect("taken off");
            },
            true,
        ),
        (
            "written",
            |world, entity| assert!(world.set_component(entity, Selected)),
            true,
        ),
        (
            "a component beside it written",
            |world, entity| assert!(world.set_component(entity, Position(9))),
            false,
        ),
        (
            "taken off",
            |world, entity| {
                world.remove_component::<Selected>(entity).expect("held");
            },
            false,
        ),
    ];
    for watched in [true, false] {
        let mut world = three_domain_world();
        world.register_component::<Selected>(SemanticDomain::Spatial);
        let subject = world.spawn(Position(1));
        let neighbour = world.spawn(Position(2));
        if watched {
            // With a tick per row, one that held it before is told apart.
            world.observe(ComponentKey::of::<Selected>());
            world.add_component(neighbour, Selected).expect("bare");
        }
        let mut since = world.current_tick();
        world.end_run();

        for (what, change, seen) in changes {
            let context = format!("watched: {watched}, {what}");
            change(&mut world, subject);
            if what == "put on" {
                assert_on_one_page(&world, &[subject, neighbour], SemanticDomain::Spatial);
            }
            let look = |world: &mut World, since: Tick| {
                let alone = world.query::<(EntityId, Changed<Selected>)>().since(since);
                let alone: Vec<EntityId> = alone.map(|(entity, ())| entity).collect();
                let joined = world.query_mut::<(EntityId, &mut Position, Changed<Selected>)>();
                let joined = joined.since(since).map(|(entity, ..)| entity);
                assert_eq!(joined.collect::<Vec<_>>(), alone, "{context}");
                let key = ComponentKey::of::<Selected>();
                assert_eq!(world.holders_changed_since(key, since), alone, "{context}");
                alone
            };
            let expected = if seen { vec![subject] } else { Vec::new() };
            assert_eq!(look(&mut world, since), expected, "{context}");
            since = world.current_tick();
            world.end_run();
            assert_eq!(look(&mut world, since), Vec::new(), "{context}, seen again");
        }
    }
}

#[test]
fn the_driver_counts_marked_rows() {
    let mut world = marked_world();
    let entities: Vec<EntityId> = (0..1000).map(|n| world.spawn(Position(n))).collect();
    for (n, &entity) in entities.iter().enumerate().take(10) {
        world.add_component(entity, Chime(n as i32)).expect("new");
    }
    for &entity in &entities[8..11] {
        world.add_component(entity, Selected).expect("new");
    }
    for &entity in &entities[..500] {
        world.add_component(entity, Asleep).expect("new");
    }
    let (spatial, audio) = (SemanticDomain::Spatial, SemanticDomain::Audio);
    assert_on_one_page(&world, &entities, spatial);

    // `Audio` has 10 rows: more than are selected, fewer than are asleep.
    let driver_of_selected =
        |world: &World| walk_of::<(&Selected, &Chime, &Position)>(world).driver_domain;
    assert_eq!(driver_of_selected(&world), Some(spatial));
    let walk = walk_of::<(&Asleep, &Chime, &Position)>(&world);
    assert_eq!(walk.driver_domain, Some(audio));
    let walk = walk_of::<(&Asleep, &Chime, &Selected)>(&world);
    assert_eq!(
        walk.driver_domain,
        Some(spatial),
        "the rarest marker counts"
    );
    let found: Vec<i32> = world
        .query::<(&Selected, &Chime, &Position)>()
        .map(|(_, _, position)| position.0)
        .collect();
    assert_eq!(found, vec![8, 9]);

    // It follows the markers put on and taken off.
    for &entity in &entities[11..40] {
        world.add_component(entity, Selected).expect("new");
    }
    assert_eq!(driver_of_selected(&world), Some(audio));
    for &entity in &entities[8..40] {
        world.remove_component::<Selected>(entity).expect("held");
    }
    assert_eq!(driver_of_selected(&world), Some(spatial));
    assert_eq!(world.query::<(&Selected, &Chime)>().count(), 0);
}

// --- a marker's own code ---

thread_local! {
    /// How many [`Counted`] this test dropped, and how many it cloned.
    static COUNTS: [Cell<usize>; 2] = const { [Cell::new(0), Cell::new(0)] };
}

/// A marker counting its clones and its drops.
#[derive(Debug)]
struct Counted;
impl Clone for Counted {
    fn clone(&self) -> Self {
        COUNTS.with(|[_, clones]| clones.set(clones.get() + 1));
        Self
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        COUNTS.with(|[drops, _]| drops.set(drops.get() + 1));
    }
}
impl Component for Counted {}

/// The [`Counted`] dropped so far by this test, and those cloned.
fn counted() -> (usize, usize) {
    COUNTS.with(|[drops, clones]| (drops.get(), clones.get()))
}

#[test]
fn a_marker_with_a_drop_or_a_clone_runs_them() {
    assert_eq!(std::mem::size_of::<Counted>(), 0, "it is a marker");
    let (drops_before, clones_before) = counted();
    let since = || {
        let (drops, clones) = counted();
        (drops - drops_before, clones - clones_before)
    };
    let mut world = marked_world();
    world.register_component::<Counted>(SemanticDomain::Spatial);

    let first = world.spawn((Position(1), Counted));
    let second = world.spawn(Position(2));
    world.add_component(second, Counted).expect("new");
    let third = world.spawn((Position(3), Counted));
    assert_eq!(since(), (0, 0), "three given, moved into the world");

    world.remove_component::<Counted>(second).expect("held");
    assert_eq!(since(), (1, 0), "the one taken off");
    assert!(world.add_component(first, Counted).is_err());
    assert_eq!(since(), (2, 0), "the one refused");
    assert!(world.set_component(first, Counted));
    assert_eq!(since(), (3, 0), "the one overwritten");
    drop(world.clone_component::<Counted>(first));
    assert_eq!(since(), (4, 1), "the copy handed out");
    assert!(world.despawn(third));
    assert_eq!(since(), (5, 1), "the one of an entity despawned");

    // Moved, a row leaves a dead copy behind until compaction.
    world.add_component(first, Velocity(1)).expect("new");
    compact(&mut world);
    let (drops, clones) = since();
    assert_eq!(
        drops - 5,
        clones - 1,
        "one dropped for each made by the move"
    );
    assert!(world.get::<Counted>(first).is_some());

    // The three given, the one refused and the one written, and every clone.
    drop(world);
    let (drops, clones) = since();
    assert_eq!(drops, 5 + clones, "each value is dropped once");
}

// --- declared components ---

/// Two placed entities holding the declared `Frozen`, which has no field, one holding it
/// alone, and one placed beside them without it.
struct Declared {
    world: World,
    frozen: ComponentKey,
    placed: [EntityId; 2],
    alone: EntityId,
    bare: EntityId,
}

fn declared() -> Declared {
    let mut world = marked_world();
    let frozen = declare(&mut world, "Frozen", SemanticDomain::Spatial, Vec::new());
    let placed = [
        world.spawn(Position(0)),
        world.spawn((Position(1), Selected)),
    ];
    let alone = world.spawn(());
    let bare = world.spawn((Position(3), Asleep));
    for entity in [placed[0], placed[1], alone] {
        world
            .add_runtime_component(entity, frozen, &ScriptValue::Unit)
            .expect("Frozen attaches");
    }
    Declared {
        world,
        frozen,
        placed,
        alone,
        bare,
    }
}

impl Declared {
    fn holders(&self) -> [EntityId; 3] {
        [self.placed[0], self.placed[1], self.alone]
    }

    /// Fails unless the three hold `Frozen` and the fourth does not, each with its other
    /// components.
    fn assert_held(&self, what: &str) {
        let Self { world, frozen, .. } = self;
        assert_eq!(ordered(world.holders(*frozen)), self.holders(), "{what}");
        for entity in self.holders() {
            assert!(world.row(entity, *frozen).is_some(), "{what}: {entity:?}");
        }
        assert!(world.row(self.bare, *frozen).is_none(), "{what}: the bare");
        let numbers = [self.placed[0], self.placed[1], self.alone, self.bare]
            .map(|entity| world.get::<Position>(entity).map(|position| position.0));
        assert_eq!(numbers, [Some(0), Some(1), None, Some(3)], "{what}");
        assert_eq!(holding::<Selected>(world), vec![self.placed[1]], "{what}");
        assert_eq!(holding::<Asleep>(world), vec![self.bare], "{what}");
    }
}

#[test]
fn a_declared_component_without_fields_is_a_marker() {
    let mut scene = declared();
    scene.assert_held("declared");
    let (frozen, bare, holders) = (scene.frozen, scene.bare, scene.holders());
    let world = &mut scene.world;
    let spatial = SemanticDomain::Spatial;
    assert_on_one_page(world, &[scene.placed[0], scene.placed[1], bare], spatial);
    assert_moves_no_row(world, spatial, "a declared marker on", |world| {
        world
            .add_runtime_component(bare, frozen, &ScriptValue::Unit)
            .expect("Frozen attaches");
    });
    assert!(world.row(bare, frozen).is_some());
    assert_moves_no_row(world, spatial, "a declared marker off", |world| {
        assert!(world.remove_component_by_key(bare, frozen));
    });
    assert!(!world.remove_component_by_key(bare, frozen), "already off");

    let unit = ScriptValue::Unit;
    assert_eq!(
        world.add_runtime_component(holders[0], frozen, &unit),
        Err(RowError::AlreadyAttached)
    );
    let unknown = patch(&[("depth", ScriptValue::Int(1))]);
    assert!(matches!(
        world.add_runtime_component(bare, frozen, &unknown),
        Err(RowError::UnknownField { .. })
    ));
    assert!(world.row(bare, frozen).is_none(), "nothing is attached");
    let row = world.row(holders[0], frozen).expect("held");
    assert_eq!((row.key(), row.field(0)), (frozen, None));
    assert_eq!(world.declared_row(holders[0], frozen), Some(Vec::new()));
    assert_eq!(world.declared_row(bare, frozen), None);
    let mut rows = world.declared_rows(frozen);
    rows.sort_by_key(|(entity, _)| entity.index);
    assert_eq!(rows, holders.map(|entity| (entity, Vec::new())));

    // What a script's `with` and `without` read.
    let names = ["Frozen", "Position", "Selected"].map(ComponentName::new);
    let projection = world.project_components(&names);
    let working = FrameComponents::new(Arc::new(projection));
    assert_eq!(working.matching(&["Frozen"], &[]), holders);
    assert_eq!(working.matching(&["Position"], &["Frozen"]), vec![bare]);
    assert_eq!(
        working.matching(&["Position", "Frozen", "Selected"], &[]),
        vec![holders[1]]
    );
}

#[test]
fn a_declared_marker_gains_a_field_and_loses_it() {
    let mut scene = declared();
    let (frozen, holders) = (scene.frozen, scene.holders());
    // One held it and gave it up, its dead row still marked: it is no holder.
    let former = scene.world.spawn(Chime(4));
    let attached = scene
        .world
        .add_runtime_component(former, frozen, &ScriptValue::Unit);
    attached.expect("Frozen attaches");
    scene.world.add_component(former, Velocity(4)).expect("new");
    assert!(scene.world.remove_component_by_key(former, frozen));
    let since = scene.world.current_tick();
    scene.world.end_run();
    let depth = || layout(vec![field("depth", FieldKind::Int, ScriptValue::Int(7))]);

    let report = scene.world.relayout(frozen, depth()).expect("declared");
    assert_eq!(report.component, "Frozen");
    assert_eq!(report.defaulted, vec!["depth".to_owned()]);
    assert!(report.dropped.is_empty() && report.lost_nothing());
    scene.assert_held("given a field");
    for entity in holders {
        let value = read(&scene.world, entity, frozen, "depth");
        assert_eq!(value, Some(ScriptValue::Int(7)), "the default");
        let (page, _) = page_of(&scene.world, entity, SemanticDomain::Spatial);
        assert!(page.keys.contains(&frozen), "a page names what holds data");
    }
    let written = scene.world.holders_changed_since(frozen, since);
    assert_eq!(ordered(written), holders, "each is written");
    let moved: Vec<EntityId> = scene
        .world
        .query::<(EntityId, Changed<Position>)>()
        .since(since)
        .map(|(entity, ())| entity)
        .collect();
    assert_eq!(moved, Vec::new(), "a component beside it is not");

    for (n, entity) in holders.into_iter().enumerate() {
        let value = ScriptValue::Int(n as i64);
        write(&mut scene.world, entity, frozen, "depth", value).expect("an int fits");
    }
    let since = scene.world.current_tick();
    scene.world.end_run();
    let report = scene
        .world
        .relayout(frozen, layout(Vec::new()))
        .expect("declared");
    assert_eq!(report.dropped, vec!["depth".to_owned()]);
    assert!(report.defaulted.is_empty());
    let mut lost: Vec<(EntityId, ScriptValue)> = report
        .lost_in("depth", LossCause::FieldDropped)
        .map(|lost| (lost.entity, lost.was.clone()))
        .collect();
    lost.sort_by_key(|(entity, _)| entity.index);
    let values = (0..).map(ScriptValue::Int);
    assert_eq!(lost, holders.into_iter().zip(values).collect::<Vec<_>>());
    scene.assert_held("left without a field");
    let written = scene.world.holders_changed_since(frozen, since);
    assert_eq!(ordered(written), holders, "each is written");

    compact(&mut scene.world);
    scene.assert_held("compacted");
    let entities = [scene.placed[0], scene.placed[1], scene.bare];
    assert_on_one_page(&scene.world, &entities, SemanticDomain::Spatial);
    // The three holders', the bare one's, and the two of the one that gave it up.
    assert_eq!(total_rows(&scene.world), 6, "a row per entity and domain");
}

#[test]
fn a_marker_changes_domain() {
    let mut scene = declared();
    let (frozen, holders) = (scene.frozen, scene.holders());
    let (spatial, audio) = (SemanticDomain::Spatial, SemanticDomain::Audio);
    let rows = |world: &World, domain| holders.map(|entity| location(world, entity, domain));
    let since = scene.world.current_tick();
    scene.world.end_run();
    let [first, second, _] = rows(&scene.world, spatial);
    let before = epochs(&scene.world);

    scene
        .world
        .move_component_domain(frozen, audio)
        .expect("declared");
    scene.assert_held("moved");
    assert_eq!(
        rows(&scene.world, spatial),
        [first, second, None],
        "the rows holding more stay where they are"
    );
    assert!(rows(&scene.world, audio).iter().all(Option::is_some));
    assert_eq!(location(&scene.world, scene.bare, audio), None);
    for domain in [spatial, audio] {
        assert!(scene.world.domain_epoch(domain) > before[domain.index()]);
    }
    let changed = |world: &World| world.holders_changed_since(frozen, since);
    assert_eq!(changed(&scene.world), Vec::new(), "a move is no change");

    // Back with no compaction between, past the rows it left.
    scene
        .world
        .move_component_domain(frozen, spatial)
        .expect("declared");
    scene.assert_held("moved back");
    assert_eq!(rows(&scene.world, audio), [None; 3]);
    assert_eq!(changed(&scene.world), Vec::new(), "a move is no change");
    compact(&mut scene.world);
    scene.assert_held("compacted");
    assert_eq!(total_rows(&scene.world), 4, "one row each");
    assert_eq!(pages_with_orphans(&scene.world), Vec::<usize>::new());
}
