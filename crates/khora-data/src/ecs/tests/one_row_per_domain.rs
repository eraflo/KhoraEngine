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

//! A page holds components of one domain: an entity has one row in each domain it
//! has components in, and what happens to one leaves the others where they are.
//!
//! See the book: concepts/ecs.md, "The storage model".

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::math::Vec3;
use khora_core::script::{ComponentName, ScriptValue};
use khora_macros::Component;

use super::clean_pages::{
    assert_located_where_it_has_components, domains_of, has_bit, location, pages_with_orphans,
    scene_step, three_domain_world, Chime, Churn,
};
use super::runtime_components::{declare, field, patch, read, write};
use super::{total_rows, Position, RenderId, RenderLayer, RenderTag, Velocity};
use crate::ecs::query::Without;
use crate::ecs::{
    AudioListener, Children, ColumnTicks, Component, ComponentKey, ComponentPage, FieldKind, Light,
    Member, Name, PageIndex, Parent, SemanticDomain, Transform, World,
};
use crate::scene::save::{capture_save, compose, prepare_game};
use crate::scene::snapshot::{prepare_snapshot, write_snapshot};
use crate::scene::stamp::{lay_stamp, NoStamps, StampSource};
use crate::scene::{apply, capture_subtree, capture_world, Identity, SceneRecord};
use crate::tests::rng::Rng;

/// `keys` as a page lists them.
fn signature(keys: &[ComponentKey]) -> Vec<ComponentKey> {
    let mut keys = keys.to_vec();
    keys.sort();
    keys
}

/// `entity`'s row in `domain`, which it must have.
fn row_in(world: &World, entity: EntityId, domain: SemanticDomain) -> PageIndex {
    location(world, entity, domain).unwrap_or_else(|| panic!("{entity:?} has no row in {domain:?}"))
}

/// The page holding `entity`'s row in `domain`, which it must have.
fn page_in(world: &World, entity: EntityId, domain: SemanticDomain) -> &ComponentPage {
    &world.storage.pages[row_in(world, entity, domain).page_id as usize]
}

/// Fails if a live row of `world` is on a page naming another domain than the one it is in.
///
/// Dead rows are left out: a declared component changes domain, and the page it
/// leaves keeps its key until compaction.
fn assert_every_live_row_is_in_a_page_of_its_domain(world: &World, context: &str) {
    for entity in world.iter_entities() {
        for domain in SemanticDomain::ALL {
            let Some(at) = location(world, entity, domain) else {
                continue;
            };
            let page = &world.storage.pages[at.page_id as usize];
            assert_eq!(
                page.entities.get(at.row_index as usize),
                Some(&entity),
                "{context}: the row {entity:?} is located on in {domain:?}"
            );
            assert_eq!(
                domains_of(world, page),
                vec![domain],
                "{context}: the domains of page {}, {entity:?}'s in {domain:?}",
                at.page_id
            );
        }
    }
}

/// Everything a change made in another domain must leave as it was.
#[derive(Debug, PartialEq)]
struct Stored {
    epoch: u64,
    /// Where each entity of the world is.
    rows: Vec<(EntityId, Option<PageIndex>)>,
    pages: Vec<StoredPage>,
}

/// One page of a domain: its order version, its rows and their ticks.
#[derive(Debug, PartialEq)]
struct StoredPage {
    id: usize,
    order: u64,
    entities: Vec<EntityId>,
    ticks: Vec<(ComponentKey, Option<ColumnTicks>)>,
}

/// What `world` stores in `domain`, for `entities`; a page slot waiting for reuse is no page.
fn stored(world: &World, domain: SemanticDomain, entities: &[EntityId]) -> Stored {
    let pages = world.storage.pages.iter().enumerate();
    Stored {
        epoch: world.domain_epoch(domain),
        rows: entities
            .iter()
            .map(|&entity| (entity, location(world, entity, domain)))
            .collect(),
        pages: pages
            .filter(|(id, _)| !world.storage.free_pages.contains(&(*id as u32)))
            .filter(|(_, page)| domains_of(world, page).contains(&domain))
            .map(|(id, page)| StoredPage {
                id,
                order: page.order(),
                entities: page.entities.clone(),
                ticks: page
                    .keys
                    .iter()
                    .map(|key| (*key, page.column_ticks(*key).cloned()))
                    .collect(),
            })
            .collect(),
    }
}

/// Three entities over `Spatial`, `Render` and `Audio`, each domain's rows written at
/// a tick of its own, all in the past.
///
/// One component of each domain is observed, so its rows keep their ticks.
fn three_bundles() -> (World, [EntityId; 3]) {
    let mut world = three_domain_world();
    for key in [
        ComponentKey::of::<Position>(),
        ComponentKey::of::<RenderId>(),
        ComponentKey::of::<Chime>(),
    ] {
        world.observe(key);
    }
    let entities = [1, 2, 3].map(|n| world.spawn((Position(n), RenderId(10 * n), Chime(100 * n))));
    world.end_run();
    assert!(world.set_component(entities[1], RenderId(21)));
    world.end_run();
    assert!(world.set_component(entities[1], Chime(201)));
    world.end_run();
    (world, entities)
}

#[test]
fn a_bundle_writes_one_row_in_each_of_its_domains() {
    let mut world = three_domain_world();
    let first = world.spawn((Position(1), RenderId(2), Chime(3), Velocity(4), RenderTag));
    let second = world.spawn((
        RenderTag,
        Chime(30),
        Velocity(40),
        RenderId(20),
        Position(10),
    ));

    let expected = [
        (
            SemanticDomain::Spatial,
            signature(&[
                ComponentKey::of::<Position>(),
                ComponentKey::of::<Velocity>(),
            ]),
        ),
        (
            SemanticDomain::Render,
            // `RenderTag` holds nothing: a mark of the row, never of the page.
            signature(&[ComponentKey::of::<RenderId>()]),
        ),
        (
            SemanticDomain::Audio,
            signature(&[ComponentKey::of::<Chime>()]),
        ),
    ];
    for (domain, keys) in &expected {
        let page = page_in(&world, first, *domain);
        assert_eq!(&page.keys, keys, "the components of the {domain:?} page");
        assert_eq!(page.entities, vec![first, second], "{domain:?}");
        assert_eq!(
            row_in(&world, second, *domain).page_id,
            row_in(&world, first, *domain).page_id,
            "{domain:?}: the order of a tuple does not choose the page"
        );
    }
    for domain in SemanticDomain::ALL {
        let named = expected.iter().any(|(expected, _)| *expected == domain);
        for entity in [first, second] {
            assert_eq!(location(&world, entity, domain).is_some(), named);
            assert_eq!(has_bit(&world, entity, domain), named, "{domain:?}");
        }
    }
    assert_eq!(world.storage.pages.len(), expected.len());

    for (entity, times) in [(first, 1), (second, 10)] {
        assert_eq!(world.get::<Position>(entity), Some(&Position(times)));
        assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(2 * times)));
        assert_eq!(world.get::<Chime>(entity), Some(&Chime(3 * times)));
        assert_eq!(world.get::<Velocity>(entity), Some(&Velocity(4 * times)));
        assert_eq!(world.get::<RenderTag>(entity), Some(&RenderTag));
    }
}

#[test]
fn every_page_holds_components_of_one_domain() {
    for seed in 1..=8 {
        let mut churn = Churn::new(seed);
        for step in 0..300 {
            let context = format!("seed {seed}, step {step}, {}", churn.step());
            assert_every_live_row_is_in_a_page_of_its_domain(&churn.world, &context);
            assert_located_where_it_has_components(&churn.world, &churn.live, &context);
        }
    }
    // Copies, loads and a declared component changing domain.
    for seed in 1..=8 {
        let mut rng = Rng::new(seed);
        let mut world = World::new();
        let declared = declare(&mut world, "Marked", SemanticDomain::Spatial, Vec::new());
        for step in 0..200 {
            let done = scene_step(&mut world, declared, &mut rng);
            let context = format!("scene seed {seed}, step {step}, {done}");
            let live: Vec<EntityId> = world.iter_entities().collect();
            assert_every_live_row_is_in_a_page_of_its_domain(&world, &context);
            assert_located_where_it_has_components(&world, &live, &context);
        }

        while world.run_compaction(4) > 0 {}
        let live_rows: usize = world
            .iter_entities()
            .map(|entity| {
                let domains = SemanticDomain::ALL.into_iter();
                domains
                    .filter(|domain| location(&world, entity, *domain).is_some())
                    .count()
            })
            .sum();
        assert_eq!(
            total_rows(&world),
            live_rows,
            "scene seed {seed}: compacted, a row per domain of each entity and no other"
        );
    }
}

/// A stamp source knowing one stamp, whatever id it is asked for.
struct OneStamp(SceneRecord);

impl StampSource for OneStamp {
    fn stamp(&self, _: AssetUUID) -> Result<SceneRecord, String> {
        Ok(self.0.clone())
    }
}

/// What a lamp is made of: components of three domains.
fn lamp_bundle() -> (Transform, Light, Name, AudioListener) {
    (
        Transform::identity(),
        Light::default(),
        Name::new("lamp"),
        AudioListener,
    )
}

/// Hangs `lamp` on a holder of its own, which it returns.
fn hang(world: &mut World, lamp: EntityId) -> EntityId {
    let holder = world.spawn(Name::new("holder"));
    assert!(world.set_parent(lamp, Some(holder)));
    holder
}

/// A world of one lamp and its holder, both authored; returns the holder, then the lamp.
fn one_lamp() -> (World, EntityId, EntityId) {
    let mut world = World::new();
    let lamp = world.spawn(lamp_bundle());
    let holder = hang(&mut world, lamp);
    for entity in [holder, lamp] {
        world.mark_authored(entity).expect("it is alive");
    }
    (world, holder, lamp)
}

/// The lamp among the entities a load brought into `world`.
fn loaded_lamp(world: &World, entities: &[(PersistentId, EntityId)]) -> EntityId {
    let mut loaded = entities.iter().map(|(_, entity)| *entity);
    loaded
        .find(|entity| world.get::<Light>(*entity).is_some())
        .expect("the load brought the lamp")
}

/// Makes a lamp in `world` in every way there is, each named.
fn lamps_made_every_way(world: &mut World) -> Vec<(&'static str, EntityId)> {
    let mut made = Vec::new();

    let bundled = world.spawn(lamp_bundle());
    let bundled_holder = hang(world, bundled);
    made.push(("a bundle", bundled));

    let grown = world.spawn(AudioListener);
    hang(world, grown);
    world.add_component(grown, Name::new("lamp")).expect("new");
    world.add_component(grown, Light::default()).expect("new");
    world
        .add_component(grown, Transform::identity())
        .expect("new");
    made.push(("one component at a time", grown));

    let reserved = world.reserver().reserve();
    assert!(world.spawn_at(reserved, lamp_bundle()));
    hang(world, reserved);
    made.push(("a spawn at a reserved id", reserved));

    let copy = capture_subtree(world, bundled_holder).expect("the lamp is captured");
    let copied = apply(world, &copy, Identity::Fresh).expect("the copy is brought in");
    made.push(("a subtree copy", loaded_lamp(world, &copied.entities)));

    let (mut authored, holder, lamp) = one_lamp();
    let scene = capture_world(&authored).expect("the scene is captured");
    let loaded = apply(world, &scene, Identity::Fresh).expect("the scene loads");
    made.push(("a scene load", loaded_lamp(world, &loaded.entities)));

    let snapshot =
        write_snapshot(&authored, &crate::scene::NoStamps).expect("the snapshot is written");
    let restored = prepare_snapshot(world, snapshot)
        .expect("the snapshot is read")
        .commit(world, Identity::Fresh);
    made.push(("a snapshot", loaded_lamp(world, &restored.entities)));

    let stamp = capture_subtree(&authored, holder).expect("the stamp is captured");
    let imprint =
        lay_stamp(world, AssetUUID::new(), &OneStamp(stamp)).expect("the stamp is instantiated");
    let members = world.get::<Children>(imprint).expect("it holds the lamp");
    made.push(("an imprint", members.0[0]));

    // The scene knows the lamp without its ear, which it was given in play.
    authored
        .remove_component::<AudioListener>(lamp)
        .expect("held");
    let base = capture_world(&authored).expect("the scene is captured");
    authored.add_component(lamp, AudioListener).expect("new");
    let save =
        capture_save(&authored, AssetUUID::new(), &base, &NoStamps).expect("the game is saved");
    let resumed = compose(&base, &save, &NoStamps)
        .and_then(|record| prepare_game(world, record))
        .expect("the game is read")
        .commit(world, Identity::Fresh);
    made.push(("a game save", loaded_lamp(world, &resumed.entities)));

    made
}

#[test]
fn an_entity_is_stored_alike_however_it_was_made() {
    let mut world = World::new();
    let lamps = lamps_made_every_way(&mut world);
    let (_, bundled) = lamps[0];

    for (how, lamp) in &lamps {
        // A part of an imprint is tied to it, in the row of its other components.
        let tied = *how == "an imprint";
        assert_eq!(world.get::<Member>(*lamp).is_some(), tied, "made by {how}");
        for domain in SemanticDomain::ALL {
            let expected = match domain {
                SemanticDomain::Spatial => {
                    let mut keys = vec![
                        ComponentKey::of::<Transform>(),
                        ComponentKey::of::<Name>(),
                        ComponentKey::of::<Parent>(),
                    ];
                    keys.extend(tied.then(ComponentKey::of::<Member>));
                    Some(signature(&keys))
                }
                SemanticDomain::Render => Some(vec![ComponentKey::of::<Light>()]),
                // The marker it holds there is its row's: the page names none.
                SemanticDomain::Audio => Some(Vec::new()),
                _ => None,
            };
            let page = |entity| {
                let at = location(&world, entity, domain)?;
                Some(at.page_id as usize)
            };
            let keys = page(*lamp).map(|id| world.storage.pages[id].keys.clone());
            assert_eq!(keys, expected, "made by {how}: its {domain:?} components");
            if !(tied && domain == SemanticDomain::Spatial) {
                assert_eq!(
                    page(*lamp),
                    page(bundled),
                    "made by {how}: its {domain:?} page"
                );
            }
        }
        assert_eq!(world.get::<Name>(*lamp).map(Name::as_str), Some("lamp"));
        assert!(
            world.get::<AudioListener>(*lamp).is_some(),
            "made by {how}: its ear"
        );
    }
}

/// A saved component whose domain each world here chooses, as a build of a game does.
#[derive(Debug, Clone, PartialEq, Default, Component)]
struct Buoyancy {
    lift: f32,
}

/// A world of the build that stores [`Buoyancy`] in `domain`.
fn build_storing_buoyancy_in(domain: SemanticDomain) -> World {
    let mut world = World::new();
    world.register_component::<Buoyancy>(domain);
    world
}

#[test]
fn a_scene_opens_after_a_rust_component_changed_domain() {
    let place = Vec3::new(1.0, 2.0, 3.0);
    let mut saved = build_storing_buoyancy_in(SemanticDomain::Render);
    let boat = saved.spawn((Transform::from_translation(place), Buoyancy { lift: 4.0 }));
    let id = saved.mark_authored(boat).expect("it is alive");
    let scene = capture_world(&saved).expect("the scene is captured");

    let mut world = build_storing_buoyancy_in(SemanticDomain::Spatial);
    apply(&mut world, &scene, Identity::Keep).expect("every value in it is one this build reads");

    let boat = world.entity_with_id(id).expect("loaded");
    assert_eq!(world.get::<Buoyancy>(boat), Some(&Buoyancy { lift: 4.0 }));
    assert_eq!(
        world.get::<Transform>(boat).map(|at| at.translation),
        Some(place)
    );
    let page = page_in(&world, boat, SemanticDomain::Spatial);
    assert_eq!(
        page.keys,
        signature(&[
            ComponentKey::of::<Transform>(),
            ComponentKey::of::<Buoyancy>()
        ]),
        "one row, as an entity spawned with both has"
    );
}

#[test]
fn a_tree_keeps_its_links_when_a_component_of_its_members_changed_domain() {
    let mut saved = build_storing_buoyancy_in(SemanticDomain::Render);
    let root = saved.spawn((Transform::default(), Buoyancy { lift: 0.0 }));
    // Every other member has none, so rows joined and rows placed as saved mix.
    let children: Vec<EntityId> = (1..=6)
        .map(|n| {
            let child = saved.spawn(Transform::default());
            if n % 2 == 0 {
                let lift = Buoyancy { lift: n as f32 };
                saved.add_component(child, lift).expect("alive");
            }
            assert!(saved.set_parent(child, Some(root)));
            child
        })
        .collect();
    let ids: Vec<_> = std::iter::once(root)
        .chain(children)
        .map(|entity| saved.mark_authored(entity).expect("alive"))
        .collect();
    let scene = capture_world(&saved).expect("the scene is captured");

    let mut world = build_storing_buoyancy_in(SemanticDomain::Spatial);
    apply(&mut world, &scene, Identity::Keep).expect("the scene loads");

    let loaded: Vec<EntityId> = ids
        .iter()
        .map(|id| world.entity_with_id(*id).expect("loaded"))
        .collect();
    let (root, children) = (loaded[0], &loaded[1..]);
    assert_eq!(world.get::<Children>(root).expect("a parent").0, children);
    for (n, &child) in children.iter().enumerate() {
        assert_eq!(world.get::<Parent>(child), Some(&Parent(root)));
        let lift = (n % 2 == 1).then_some((n + 1) as f32);
        assert_eq!(world.get::<Buoyancy>(child).map(|b| b.lift), lift);
    }
    assert_eq!(total_rows(&world), loaded.len(), "each is one Spatial row");
    assert_eq!(world.run_compaction(1), 0, "no row was moved to get there");
}

#[test]
fn an_entity_with_nothing_has_no_row() {
    let mut authored = World::new();
    let nothing = authored.spawn(());
    authored.mark_authored(nothing).expect("it is alive");
    let scene = capture_world(&authored).expect("the scene is captured");

    let mut world = three_domain_world();
    let spawned = world.spawn(());
    let reserved = world.reserve_entity();
    assert!(world.spawn_reserved(reserved));
    let at_an_id = world.reserver().reserve();
    assert!(world.spawn_at(at_an_id, ()));
    let applied = apply(&mut world, &scene, Identity::Keep).expect("the scene loads");
    let (_, loaded) = applied.entities[0];

    let mut entities = vec![spawned, reserved, at_an_id, loaded];
    assert_eq!(world.storage.pages.len(), 0, "no page is made for them");
    assert_eq!(world.entity_count(), 4);
    for &entity in &entities {
        assert!(world.contains(entity), "{entity:?} is alive");
        for domain in SemanticDomain::ALL {
            assert_eq!(location(&world, entity, domain), None);
            assert!(!has_bit(&world, entity, domain));
        }
    }
    entities.sort_by_key(|entity| entity.index);
    let mut seen: Vec<EntityId> = world.query::<EntityId>().collect();
    seen.sort_by_key(|entity| entity.index);
    assert_eq!(seen, entities, "an entity-only query yields each once");

    // Each can take a component, and is then stored as any other.
    for (n, &entity) in entities.iter().enumerate() {
        world
            .add_component(entity, Position(n as i32))
            .expect("it holds nothing");
        assert_eq!(world.get::<Position>(entity), Some(&Position(n as i32)));
        assert_eq!(total_rows(&world), n + 1, "one row for each that has some");
    }
    assert_eq!(pages_with_orphans(&world), Vec::<usize>::new());

    // One gives its component up, and dies with nothing.
    world
        .remove_component::<Position>(entities[0])
        .expect("it holds one");
    while world.run_compaction(1) > 0 {}
    assert_eq!(total_rows(&world), 3);
    for (gone, &entity) in entities.iter().enumerate() {
        assert!(world.despawn(entity));
        assert!(!world.contains(entity));
        assert_eq!(world.entity_count(), 3 - gone);
    }
    assert_eq!(total_rows(&world), 0, "none leaves a row");
    assert_eq!(world.query::<EntityId>().count(), 0);
}

#[test]
fn a_migration_leaves_the_other_domains_alone() {
    let (mut world, entities) = three_bundles();
    let [_, moved, _] = entities;
    let unmoved = |world: &World, moving: SemanticDomain| -> Vec<(SemanticDomain, Stored)> {
        let domains = SemanticDomain::ALL.into_iter();
        domains
            .filter(|domain| *domain != moving)
            .map(|domain| (domain, stored(world, domain, &entities)))
            .collect()
    };

    let before = unmoved(&world, SemanticDomain::Spatial);
    let old = row_in(&world, moved, SemanticDomain::Spatial);
    let epoch = world.domain_epoch(SemanticDomain::Spatial);
    let left = world.add_component(moved, Velocity(5)).expect("new");
    assert_eq!(left, Some(old), "the row it left is returned");
    assert_eq!(unmoved(&world, SemanticDomain::Spatial), before, "added");
    assert!(world.domain_epoch(SemanticDomain::Spatial) > epoch);
    world.remove_component::<Velocity>(moved).expect("held");
    assert_eq!(unmoved(&world, SemanticDomain::Spatial), before, "removed");
    while world.run_compaction(1) > 0 {}
    assert_eq!(
        unmoved(&world, SemanticDomain::Spatial),
        before,
        "the rows left behind reclaimed"
    );

    // Neither the first domain nor the last is a special one.
    let before = unmoved(&world, SemanticDomain::Render);
    world.add_component(moved, RenderLayer(5)).expect("new");
    world.remove_component::<RenderLayer>(moved).expect("held");
    while world.run_compaction(1) > 0 {}
    assert_eq!(unmoved(&world, SemanticDomain::Render), before);

    assert_eq!(world.get::<Position>(moved), Some(&Position(2)));
    assert_eq!(world.get::<RenderId>(moved), Some(&RenderId(21)));
    assert_eq!(world.get::<Chime>(moved), Some(&Chime(201)));
}

#[test]
fn giving_up_a_domain_moves_no_row() {
    let (mut world, entities) = three_bundles();
    let [first, entity, last] = entities;
    world.add_component(entity, Velocity(5)).expect("new");
    while world.run_compaction(1) > 0 {}
    let kept = |world: &World| {
        [SemanticDomain::Render, SemanticDomain::Audio]
            .map(|domain| stored(world, domain, &entities))
    };
    let before = kept(&world);
    let rows_before = total_rows(&world);
    let old = row_in(&world, entity, SemanticDomain::Spatial);

    let returned = world.remove_component_domain::<Position>(entity);

    assert_eq!(returned, Some(old), "the row left behind is returned");
    assert_eq!(kept(&world), before, "the domains it keeps");
    assert_eq!(total_rows(&world), rows_before, "no row was made");
    assert_eq!(pages_with_orphans(&world), vec![old.page_id as usize]);
    assert_eq!(location(&world, entity, SemanticDomain::Spatial), None);
    assert!(!has_bit(&world, entity, SemanticDomain::Spatial));
    assert_eq!(world.get::<Position>(entity), None);
    assert_eq!(world.get::<Velocity>(entity), None);
    assert_eq!(world.get::<RenderId>(entity), Some(&RenderId(21)));
    assert_eq!(world.get::<Chime>(entity), Some(&Chime(201)));
    let without: Vec<i32> = world
        .query::<(&RenderId, Without<Position>)>()
        .map(|(render, _)| render.0)
        .collect();
    assert_eq!(without, vec![21], "a filter on what was given up finds it");
    assert_eq!(
        world.remove_component_domain::<Position>(entity),
        None,
        "there is nothing left to give up"
    );

    while world.run_compaction(1) > 0 {}
    assert_eq!(kept(&world), before, "the dead row reclaimed");
    assert_eq!(total_rows(&world), rows_before - 1);
    assert_eq!(world.get::<Position>(first), Some(&Position(1)));
    assert_eq!(world.get::<Position>(last), Some(&Position(3)));

    world.add_component(entity, Position(6)).expect("given up");
    assert_eq!(kept(&world), before, "taken back");
    assert_eq!(world.get::<Position>(entity), Some(&Position(6)));
}

#[test]
fn a_despawn_moves_rows_only_where_the_entity_had_some() {
    let mut world = three_domain_world();
    let gone = world.spawn((Position(1), RenderId(10)));
    let moving = world.spawn((Position(2), Velocity(2), Chime(200)));
    let everywhere = world.spawn((Position(3), RenderId(30), Chime(300)));
    let survivors = [moving, everywhere];
    let row_left = |domain| row_in(&world, gone, domain);
    let left = [SemanticDomain::Spatial, SemanticDomain::Render].map(row_left);
    let velocities = row_in(&world, moving, SemanticDomain::Spatial).page_id as usize;
    world.end_run();
    let audio = stored(&world, SemanticDomain::Audio, &survivors);
    let order_of_velocities = world.storage.pages[velocities].order();
    let epoch = |world: &World, domain| world.domain_epoch(domain);
    let spatial = epoch(&world, SemanticDomain::Spatial);
    let render = epoch(&world, SemanticDomain::Render);

    assert!(world.despawn(gone));

    // The last row of each page it was in takes the place it left.
    assert_eq!(
        [SemanticDomain::Spatial, SemanticDomain::Render]
            .map(|domain| location(&world, everywhere, domain)),
        left.map(Some),
    );
    assert!(epoch(&world, SemanticDomain::Spatial) > spatial);
    assert!(epoch(&world, SemanticDomain::Render) > render);
    assert_eq!(
        stored(&world, SemanticDomain::Audio, &survivors),
        audio,
        "it had nothing in `Audio`"
    );
    assert_eq!(
        world.storage.pages[velocities].order(),
        order_of_velocities,
        "it had no row in this page of `Spatial`"
    );
    assert_eq!(total_rows(&world), 5);
    assert_eq!(pages_with_orphans(&world), Vec::<usize>::new());

    assert_eq!(world.get::<Position>(moving), Some(&Position(2)));
    assert_eq!(world.get::<Velocity>(moving), Some(&Velocity(2)));
    assert_eq!(world.get::<Chime>(moving), Some(&Chime(200)));
    assert_eq!(world.get::<Position>(everywhere), Some(&Position(3)));
    assert_eq!(world.get::<RenderId>(everywhere), Some(&RenderId(30)));
    assert_eq!(world.get::<Chime>(everywhere), Some(&Chime(300)));
    for domain in SemanticDomain::ALL {
        assert!(!has_bit(&world, gone, domain));
    }
}

/// A component whose drop panics once, when armed.
struct PanicsOnDrop(Arc<AtomicBool>);
impl Clone for PanicsOnDrop {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}
impl Component for PanicsOnDrop {}
impl Drop for PanicsOnDrop {
    fn drop(&mut self) {
        if self.0.swap(false, Ordering::Relaxed) {
            panic!("an armed `PanicsOnDrop` is dropped");
        }
    }
}

#[test]
fn a_despawn_that_unwinds_in_one_domain_leaves_no_ghost_in_the_others() {
    let mut world = three_domain_world();
    world.register_component::<PanicsOnDrop>(SemanticDomain::Spatial);
    let armed = Arc::new(AtomicBool::new(false));
    let gone = world.spawn((PanicsOnDrop(Arc::clone(&armed)), RenderId(1)));

    armed.store(true, Ordering::Relaxed);
    let unwound = catch_unwind(AssertUnwindSafe(|| world.despawn(gone)));
    assert!(unwound.is_err(), "dropping its Spatial component unwinds");

    assert!(!world.contains(gone));
    while world.run_compaction(1) > 0 {}
    assert_eq!(total_rows(&world), 0, "its `Render` row went with it");
}

/// Fails unless each of `holders` holds the declared `wake` alone on its row of
/// `domain`, with the strength beside it, and nothing holds it elsewhere.
fn assert_wakes_live_in(
    world: &World,
    wake: ComponentKey,
    holders: &[(EntityId, i64)],
    domain: SemanticDomain,
    context: &str,
) {
    for &(entity, strength) in holders {
        for other in [SemanticDomain::Spatial, SemanticDomain::Audio] {
            assert_eq!(has_bit(world, entity, other), other == domain, "{context}");
        }
        let page = page_in(world, entity, domain);
        let row = row_in(world, entity, domain).row_index as usize;
        assert_eq!(page.keys, vec![wake], "{context}");
        assert_eq!(page.entities[row], entity, "{context}");
        assert_eq!(
            read(world, entity, wake, "strength"),
            Some(ScriptValue::Int(strength)),
            "{context}: {entity:?}'s strength"
        );
    }
    let projected = world.project_components(&[ComponentName::new("Wake")]);
    let wakes = projected.component("Wake").expect("projected");
    assert_eq!(wakes.holders(), holders.len(), "{context}: its holders");
    for (entity, _) in holders {
        assert!(wakes.has(*entity), "{context}: {entity:?}");
    }
}

#[test]
fn a_component_moved_to_another_domain_leaves_its_old_page() {
    let (here, there) = (SemanticDomain::Spatial, SemanticDomain::Audio);
    let mut world = World::new();
    let strength = field("strength", FieldKind::Int, ScriptValue::Int(0));
    let wake = declare(&mut world, "Wake", here, vec![strength]);
    let holders = [7, 8].map(|strength| {
        let entity = world.spawn(());
        world
            .add_runtime_component(
                entity,
                wake,
                &patch(&[("strength", ScriptValue::Int(strength))]),
            )
            .expect("Wake attaches");
        (entity, strength)
    });
    let page_of_first =
        |world: &World, domain: SemanticDomain| row_in(world, holders[0].0, domain).page_id;
    assert_wakes_live_in(&world, wake, &holders, here, "declared");
    let old = page_of_first(&world, here);

    world.move_component_domain(wake, there).expect("declared");
    assert_wakes_live_in(&world, wake, &holders, there, "moved");
    let new = page_of_first(&world, there);
    assert_ne!(
        new, old,
        "the page it left holds the same components, but in the domain it left"
    );
    for (entity, strength) in holders {
        write(
            &mut world,
            entity,
            wake,
            "strength",
            ScriptValue::Int(10 * strength),
        )
        .expect("an int fits");
    }

    // Back with no compaction between: its first page still holds the rows it left.
    world.move_component_domain(wake, here).expect("declared");
    let holders = holders.map(|(entity, strength)| (entity, 10 * strength));
    assert_wakes_live_in(&world, wake, &holders, here, "moved back");
    assert_ne!(page_of_first(&world, here), new);

    while world.run_compaction(1) > 0 {}
    assert_wakes_live_in(&world, wake, &holders, here, "compacted");
    assert_eq!(total_rows(&world), holders.len(), "no other row is left");
}
