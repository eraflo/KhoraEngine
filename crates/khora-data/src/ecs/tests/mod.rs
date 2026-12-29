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

mod aligned_columns;
mod asset_fields;
mod behavior_components;
mod changed;
mod clean_pages;
mod column_writes;
mod component_keys;
mod declared_markers;
mod declared_names;
mod domain_epochs;
mod domain_moves;
mod entity_count;
mod entity_count_unwind;
mod entity_reservations;
mod hierarchy;
mod hierarchy_writers;
mod landed_loads;
mod load_catalog;
mod markers;
mod mut_guard;
mod no_change_missed;
mod observed_row_arrays;
mod one_row_per_domain;
mod page_ticks;
mod photo;
mod query_driver;
mod query_mut_aliasing;
mod query_mut_writes;
mod query_plan_after_registration;
mod quiet_columns;
mod relayout;
mod reservation_holds;
mod runtime_components;
mod runtime_rows;
mod sheets;
mod spawn_refusal;
mod staged_outputs;
mod system_components;
mod tick_invariants;
mod ticks_unsaved;
mod typed_fields;
mod unit_fields;
mod world_clock;
mod write_invariants;
mod write_stamps;
mod zones;

use crate::ecs::query::Without;
use crate::ecs::SemanticDomain;

use super::component::Component;
use super::world::World;

// --- DUMMY COMPONENTS FOR TESTING ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Position(i32);
impl Component for Position {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Velocity(i32);
impl Component for Velocity {}

// A component that is Clone but not Copy, to test migration logic.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NonCopyableComponent(String);
impl Component for NonCopyableComponent {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderTag;
impl Component for RenderTag {}

// A value-carrying Render-domain component, used to prove that a survivor's
// Render data is intact (not merely present) after a despawn in another row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderId(i32);
impl Component for RenderId {}

// A second value-carrying Render component: adding or removing it migrates a Render row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderLayer(i32);
impl Component for RenderLayer {}

// --- TESTS ---

#[test]
fn derived_components_auto_register_their_domain() {
    use crate::ecs::{Camera, RigidBody};
    use std::any::TypeId;

    // `World::new` replays the `#[component(domain = ...)]` inventory — no manual list.
    let world = World::new();
    assert_eq!(
        world.component_domain(TypeId::of::<Camera>()),
        Some(SemanticDomain::Render)
    );
    assert_eq!(
        world.component_domain(TypeId::of::<RigidBody>()),
        Some(SemanticDomain::Physics)
    );
}

#[test]
fn layout_defaults_to_soa_and_access_is_recorded() {
    use crate::ecs::{Camera, LayoutPolicy};
    use std::any::TypeId;

    let mut world = World::new();

    // Every component defaults to the `Soa` layout (inert descriptor).
    assert_eq!(
        world.component_layout(TypeId::of::<Camera>()),
        Some(LayoutPolicy::Soa)
    );

    // Access counters exist once a component is registered.
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.spawn(Position(1));
    world.spawn(Position(2));

    // Baseline (spawn paths may or may not query), then two explicit scans.
    let (q0, r0) = world
        .component_access_stats(TypeId::of::<Position>())
        .expect("Position is registered");
    let _ = world.query::<&Position>().count();
    let _ = world.query::<&Position>().count();
    let (q1, r1) = world
        .component_access_stats(TypeId::of::<Position>())
        .unwrap();

    assert_eq!(q1 - q0, 2, "two queries recorded");
    assert_eq!(r1 - r0, 4, "2 rows scanned per query × 2 queries");
}

#[test]
fn test_spawn_single_entity() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    let position = Position(10);
    let velocity = Velocity(-5);
    // A fresh world may already hold slots back (its nowhere entity): the
    // spawn adds one slot to whatever it holds.
    let slots_before = world.entities.len();

    let entity_id = world.spawn((position, velocity));

    // Check the returned EntityId: a slot never used before.
    assert_eq!(
        entity_id.index as usize, slots_before,
        "The first entity should take the first unused slot"
    );
    assert_eq!(
        entity_id.generation, 0,
        "The first entity should have generation 0"
    );
    assert_eq!(world.entity_count(), 1, "One entity is alive");

    assert_eq!(
        world.entities.len(),
        slots_before + 1,
        "The spawn should add one entity entry to the world"
    );
    let (stored_id, metadata_opt) = world.entities.get(entity_id.index as usize).unwrap();
    assert!(metadata_opt.is_some(), "Entity slot should be occupied");

    let metadata = metadata_opt.as_ref().unwrap();

    assert_eq!(
        *stored_id, entity_id,
        "The stored ID should match the returned ID"
    );

    assert_eq!(
        metadata.locations.len(),
        1,
        "Should have one location entry"
    );
    let location = metadata
        .locations
        .get(SemanticDomain::Spatial)
        .expect("Spatial location should be set");
    assert_eq!(
        location.page_id, 0,
        "Location should point to the first page"
    );
    assert_eq!(
        location.row_index, 0,
        "Location should point to the first row"
    );

    assert_eq!(
        world.storage.pages.len(),
        1,
        "There should be one page allocated"
    );
    let page = &world.storage.pages[0];

    assert_eq!(page.entities.len(), 1, "The page should track one entity");
    assert_eq!(
        page.entities[0], entity_id,
        "The page should track the correct entity ID"
    );
}

#[test]
fn test_despawn_single_entity() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    let slots_before = world.entities.len();
    let entity_id = world.spawn((Position(10), Velocity(-5)));

    let despawn_result = world.despawn(entity_id);

    assert!(despawn_result);
    assert_eq!(world.entity_count(), 0, "No entity is alive");

    // Check entity list and free list: the slot stays, freed.
    assert_eq!(world.entities.len(), slots_before + 1);
    assert!(
        world
            .entities
            .get(entity_id.index as usize)
            .unwrap()
            .1
            .is_none(),
        "The entity's metadata slot should now be None"
    );
    assert_eq!(world.entities.freed_entities, vec![entity_id.index]);

    assert_eq!(world.storage.pages.len(), 1);
    let page = &world.storage.pages[0];
    assert_eq!(
        page.row_count(),
        0,
        "All rows should have been removed from the page"
    );
}

#[test]
fn test_entity_id_recycling_and_aba_protection() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    // Its index is whichever slot is free first: a world may hold one back from its start
    // (its nowhere entity).
    let id_a = world.spawn((Position(1), Velocity(1)));
    let slot = id_a.index as usize;
    assert_eq!(id_a.generation, 0);

    let despawn_result_a = world.despawn(id_a);
    assert!(despawn_result_a);
    assert_eq!(world.entities.freed_entities, vec![id_a.index]);
    assert!(world.entities.get(slot).unwrap().1.is_none());

    let id_b = world.spawn((Position(2), Velocity(2)));

    assert_eq!(
        id_b.index, id_a.index,
        "The recycled entity should reuse the freed index"
    );
    assert_eq!(
        id_b.generation, 1,
        "The generation should be incremented to 1"
    );
    assert!(
        world.entities.freed_entities.is_empty(),
        "The free list should be empty again"
    );
    assert!(
        world.entities.get(slot).unwrap().1.is_some(),
        "The slot should be occupied again"
    );

    // A stale handle fails: its generation (0) is not the slot's (1), and the world is
    // left as it was.
    let despawn_result_stale = world.despawn(id_a);
    assert!(
        !despawn_result_stale,
        "Despawning with a stale ID should fail"
    );

    assert!(
        world.entities.get(slot).unwrap().1.is_some(),
        "The slot for id_b should not have been freed"
    );
    let (current_id, _) = world.entities.get(slot).unwrap();
    assert_eq!(
        *current_id, id_b,
        "The entity in the world should still be id_b"
    );

    let despawn_result_b = world.despawn(id_b);
    assert!(
        despawn_result_b,
        "Despawning with the correct ID should succeed"
    );
    assert!(
        world.entities.get(slot).unwrap().1.is_none(),
        "The slot should be free again after the correct despawn"
    );
}

#[test]
fn test_despawn_with_swap_remove_logic() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    let entity_a = world.spawn((Position(1), Velocity(1))); // Will be at row 0
    let entity_b = world.spawn((Position(2), Velocity(2))); // Will be at row 1

    assert_eq!(
        world.storage.pages.len(),
        1,
        "Both entities should be in the same, single page"
    );
    assert_eq!(
        world.storage.pages[0].row_count(),
        2,
        "The page should have two rows"
    );

    let (_, metadata_b_before_opt) = world.entities.get(entity_b.index as usize).unwrap();
    let metadata_b_before = metadata_b_before_opt.as_ref().unwrap();
    let location_b_before = metadata_b_before
        .locations
        .get(SemanticDomain::Spatial)
        .unwrap();
    assert_eq!(location_b_before.page_id, 0);
    assert_eq!(
        location_b_before.row_index, 1,
        "Entity B should initially be at row 1"
    );

    // Despawning the first entity swap-removes its row, moving entity_b's data from row 1
    // to row 0: its metadata must follow.
    let despawn_result = world.despawn(entity_a);
    assert!(despawn_result, "Despawn should succeed");

    assert_eq!(
        world.storage.pages[0].row_count(),
        1,
        "The page should now have only one row"
    );
    assert!(
        world
            .entities
            .get(entity_a.index as usize)
            .unwrap()
            .1
            .is_none(),
        "Entity A's slot should be None"
    );
    assert!(
        world
            .entities
            .get(entity_b.index as usize)
            .unwrap()
            .1
            .is_some(),
        "Entity B's slot should still be Some"
    );

    // Entity B's metadata follows the move.
    let (_, metadata_b_after_opt) = world.entities.get(entity_b.index as usize).unwrap();
    let metadata_b_after = metadata_b_after_opt.as_ref().unwrap();
    let location_b_after = metadata_b_after
        .locations
        .get(SemanticDomain::Spatial)
        .unwrap();

    assert_eq!(
        location_b_after.page_id, 0,
        "Page ID for B should not change"
    );
    assert_eq!(
        location_b_after.row_index, 0,
        "Entity B should have been moved to row 0"
    );

    let page = &world.storage.pages[0];
    assert_eq!(
        page.entities[0], entity_b,
        "The page should now track entity B at row 0"
    );
}

#[test]
fn test_simple_query_fetches_correct_components() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    world.spawn(Position(10));

    // Not found: its own signature puts it in another page.
    world.spawn(Velocity(-5));

    world.spawn(Position(30));

    let mut found_positions = Vec::new();
    for position_ref in world.query::<&Position>() {
        found_positions.push(*position_ref);
    }

    assert_eq!(
        found_positions.len(),
        2,
        "Query should have found exactly 2 entities with a Position"
    );

    found_positions.sort_by_key(|p| p.0);

    assert_eq!(found_positions, vec![Position(10), Position(30)]);
}

#[test]
fn test_mutable_query_modifies_components() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    world.spawn(Position(10));
    world.spawn(Velocity(-5)); // This one should be ignored.
    world.spawn(Position(30));

    for mut position_ref in world.query_mut::<&mut Position>() {
        position_ref.0 *= 2;
    }

    let mut final_positions = Vec::new();
    for position_ref in world.query::<&Position>() {
        final_positions.push(*position_ref);
    }

    final_positions.sort_by_key(|p| p.0);

    assert_eq!(
        final_positions,
        vec![Position(20), Position(60)], // 10*2=20, 30*2=60
        "The mutable query should have updated the component values"
    );
}

#[test]
fn test_query_with_without_filter() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    // Spawn an entity with both components. This one should be IGNORED by the query.
    world.spawn((Position(10), Velocity(100)));

    // Spawn an entity with only a Position. This one should be FOUND.
    world.spawn(Position(20));

    let mut found_positions = Vec::new();
    for position_ref in world.query::<(&Position, Without<Velocity>)>() {
        let (pos, ()) = position_ref;
        found_positions.push(*pos);
    }

    assert_eq!(
        found_positions.len(),
        1,
        "Query should find exactly one entity"
    );
    assert_eq!(
        found_positions[0],
        Position(20),
        "Query should find the entity with only a Position"
    );
}

#[test]
fn test_tuple_query_matches_entities_with_all_components() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    // Spawn an entity with both components. Should be FOUND.
    world.spawn((Position(10), Velocity(100)));

    // Spawn an entity with only one of the required components. Should be IGNORED.
    world.spawn(Position(20));

    // Spawn another entity with both components. Should be FOUND.
    world.spawn((Position(30), Velocity(300)));

    let mut found_results = Vec::new();
    for (pos_ref, vel_ref) in world.query::<(&Position, &Velocity)>() {
        found_results.push((*pos_ref, *vel_ref));
    }

    assert_eq!(
        found_results.len(),
        2,
        "Query should find exactly two entities with both components"
    );

    found_results.sort_by_key(|(pos, _vel)| pos.0);

    assert_eq!(
        found_results,
        vec![(Position(10), Velocity(100)), (Position(30), Velocity(300))]
    );
}

#[test]
fn test_spawn_with_unregistered_component() {
    let mut world = World::default();
    // A fresh world may already hold slots back (its nowhere entity).
    let slots_before = world.entities.len();

    // `Position` is deliberately left unregistered.

    // We try to spawn an entity with a component that the world knows nothing
    // about: it has no domain, so no location could ever find it once stored.
    let result = world.try_spawn(Position(10));

    // The spawn is refused, naming the type, before anything is allocated.
    assert!(
        matches!(
            result,
            Err(super::world::SpawnError::ComponentNotRegistered { component })
                if component.contains("Position")
        ),
        "an unregistered component is refused: {result:?}"
    );
    assert_eq!(
        world.entities.len(),
        slots_before,
        "no entity slot was allocated"
    );
    assert_eq!(world.entity_count(), 0);
    assert_eq!(
        world.storage.pages.len(),
        0,
        "no page is created for a refused bundle"
    );
}

#[test]
fn test_add_component_to_new_domain() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    let entity = world.spawn(Position(100));

    let orphan_result = world.add_component(entity, RenderTag).unwrap();

    assert!(
        orphan_result.is_none(),
        "Adding to a new domain should not create an orphan"
    );

    // Check metadata: should now have TWO locations.
    let (_id, metadata_opt) = world.entities.get(entity.index as usize).unwrap();
    let metadata = metadata_opt.as_ref().unwrap();
    assert_eq!(
        metadata.locations.len(),
        2,
        "Entity should have locations in two domains"
    );

    // Check the Spatial location: it should NOT have moved.
    let spatial_loc = metadata.locations.get(SemanticDomain::Spatial).unwrap();
    assert_eq!(spatial_loc.page_id, 0);
    assert_eq!(spatial_loc.row_index, 0);

    // Check the new Render location.
    let render_loc = metadata.locations.get(SemanticDomain::Render).unwrap();
    assert_eq!(
        render_loc.page_id, 1,
        "Render component should be in a new page"
    );
    assert_eq!(render_loc.row_index, 0);

    // Check that the data is correct in both pages.
    let spatial_pos = world.get::<Position>(entity).unwrap();
    assert_eq!(spatial_pos.0, 100);
    let render_tag = world.get::<RenderTag>(entity).unwrap();
    assert_eq!(*render_tag, RenderTag);
}

#[test]
fn test_add_component_triggers_data_migration() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);
    world.register_component::<NonCopyableComponent>(SemanticDomain::Spatial);

    let entity_a = world.spawn((Position(10), NonCopyableComponent("Hello".to_string())));
    let entity_b = world.spawn((Position(20), NonCopyableComponent("World".to_string())));

    assert_eq!(
        world.storage.pages.len(),
        1,
        "Both entities should be in a single page"
    );
    let initial_loc_a = world
        .entities
        .get(entity_a.index as usize)
        .unwrap()
        .1
        .as_ref()
        .unwrap()
        .locations
        .get(SemanticDomain::Spatial)
        .unwrap();
    assert_eq!(initial_loc_a.page_id, 0);

    // Add Velocity to entity A. This forces it to migrate and should return the old location.
    let orphan_result = world.add_component(entity_a, Velocity(100)).unwrap();

    assert!(
        orphan_result.is_some(),
        "Adding to an existing domain SHOULD create an orphan"
    );
    assert_eq!(
        orphan_result.unwrap(),
        initial_loc_a,
        "The orphan location should be the original location of entity A"
    );

    // The pages, before compaction.
    assert_eq!(
        world.storage.pages.len(),
        2,
        "A new page should have been created for the new component layout"
    );

    // The old page (page 0) still contains the orphaned data for entity A
    // and the valid data for entity B. Its row count has NOT changed yet.
    let old_page = &world.storage.pages[0];
    assert_eq!(
        old_page.row_count(),
        2,
        "Old page should still have two rows (one is an orphan)"
    );

    // The new page (page 1) should now contain entity A.
    let new_page = &world.storage.pages[1];
    assert_eq!(new_page.row_count(), 1, "New page should have one entity");
    assert_eq!(
        new_page.entities[0], entity_a,
        "New page should contain entity A"
    );

    // Entity A's metadata and data.
    let (_id, metadata_a_opt) = world.entities.get(entity_a.index as usize).unwrap();
    let metadata_a = metadata_a_opt.as_ref().unwrap();
    let loc_a = metadata_a.locations.get(SemanticDomain::Spatial).unwrap();

    assert_eq!(
        loc_a.page_id, 1,
        "Entity A's metadata should point to the new page"
    );
    assert_eq!(
        loc_a.row_index, 0,
        "Entity A should be at the first row of the new page"
    );

    // Verify all of A's components are accessible at its new location.
    let pos_a = world.get::<Position>(entity_a).unwrap();
    let vel_a = world.get::<Velocity>(entity_a).unwrap();
    let non_copy_a = world.get::<NonCopyableComponent>(entity_a).unwrap();

    assert_eq!(pos_a.0, 10);
    assert_eq!(vel_a.0, 100);
    assert_eq!(non_copy_a.0, "Hello");

    // Entity B is unchanged by the migration.
    let (_id, metadata_b_opt) = world.entities.get(entity_b.index as usize).unwrap();
    let metadata_b = metadata_b_opt.as_ref().unwrap();
    let loc_b = metadata_b.locations.get(SemanticDomain::Spatial).unwrap();

    assert_eq!(
        loc_b.page_id, 0,
        "Entity B's metadata should still point to the old page"
    );

    let pos_b = world.get::<Position>(entity_b).unwrap();

    assert_eq!(pos_b.0, 20, "Entity B's data should be unaffected");
}

// --- MUTABLE QUERY TESTS ---

#[test]
fn test_simple_mutable_query_modifies_components() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.spawn(Position(10));
    world.spawn(Position(30));

    for mut position_mut in world.query_mut::<&mut Position>() {
        position_mut.0 *= 2;
    }

    let mut final_positions = Vec::new();
    for position_ref in world.query::<&Position>() {
        final_positions.push(*position_ref);
    }
    final_positions.sort_by_key(|p| p.0);
    assert_eq!(final_positions, vec![Position(20), Position(60)]);
}

#[test]
fn test_complex_mutable_query_with_filter() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    // Entity 1: Should be processed. Has Position and Velocity, but no RenderTag.
    world.spawn((Position(10), Velocity(5)));

    // Entity 2: Should be ignored. Has Position, but no Velocity.
    world.spawn(Position(20));

    // Entity 3: Should be processed.
    world.spawn((Position(30), Velocity(1)));

    // Entity 4: ignored, `Without<RenderTag>` excludes it.
    world.spawn((Position(40), Velocity(1), RenderTag));

    // A mutable Position and a read Velocity, without RenderTag: a physics system's shape.
    for (mut pos_mut, vel_ref, ()) in
        world.query_mut::<(&mut Position, &Velocity, Without<RenderTag>)>()
    {
        pos_mut.0 += vel_ref.0;
    }

    let mut final_positions = Vec::new();
    for pos in world.query::<&Position>() {
        final_positions.push(*pos);
    }
    final_positions.sort_by_key(|p| p.0);

    // Entity 1: 10 + 5 = 15
    // Entity 2: 20 (unchanged)
    // Entity 3: 30 + 1 = 31
    // Entity 4: 40 (unchanged)
    assert_eq!(
        final_positions,
        vec![Position(15), Position(20), Position(31), Position(40)]
    );
}

#[test]
fn test_transversal_lifecycle() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    // Spawn: Verify bits are set
    let entity = world.spawn((Position(1), RenderTag));

    {
        let spatial_bitset = &world.storage.domain_bitsets[SemanticDomain::Spatial.index()];
        let render_bitset = &world.storage.domain_bitsets[SemanticDomain::Render.index()];

        assert!(spatial_bitset.is_set(entity.index));
        assert!(render_bitset.is_set(entity.index));
    }

    // Remove domain: Verify bit is cleared
    world.remove_component_domain::<RenderTag>(entity).unwrap();
    {
        let render_bitset = &world.storage.domain_bitsets[SemanticDomain::Render.index()];
        let spatial_bitset = &world.storage.domain_bitsets[SemanticDomain::Spatial.index()];
        assert!(!render_bitset.is_set(entity.index));
        assert!(spatial_bitset.is_set(entity.index)); // Spatial should remain
    }

    // Add component: Verify bit is set again
    world.add_component(entity, RenderTag).unwrap();
    {
        let render_bitset = &world.storage.domain_bitsets[SemanticDomain::Render.index()];
        assert!(render_bitset.is_set(entity.index));
    }

    // Despawn: Verify all bits cleared
    world.despawn(entity);
    {
        let spatial_bitset = &world.storage.domain_bitsets[SemanticDomain::Spatial.index()];
        let render_bitset = &world.storage.domain_bitsets[SemanticDomain::Render.index()];
        assert!(!spatial_bitset.is_set(entity.index));
        assert!(!render_bitset.is_set(entity.index));
    }
}

#[test]
fn test_transversal_join() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    // Spawn entities across different domains
    world.spawn((Position(1), RenderTag)); // Entity 0: both
    world.spawn(Position(2)); // Entity 1: Spatial only
    world.spawn(RenderTag); // Entity 2: Render only
    world.spawn((Position(3), RenderTag)); // Entity 3: both

    // Native query: Spatial only
    let spatial_count = world.query::<&Position>().count();
    assert_eq!(spatial_count, 3); // 0, 1, 3

    // Transversal query: Spatial + Render
    let join_results: Vec<_> = world
        .query::<(&Position, &RenderTag)>()
        .map(|(p, _)| p.0)
        .collect();

    assert_eq!(join_results, vec![1, 3]);

    // Verify it works with QueryMut too
    for (mut p, _) in world.query_mut::<(&mut Position, &RenderTag)>() {
        p.0 += 10;
    }

    let final_results: Vec<_> = world
        .query::<(&Position, &RenderTag)>()
        .map(|(p, _)| p.0)
        .collect();
    assert_eq!(final_results, vec![11, 13]);
}

#[test]
fn test_transversal_recycled_entities() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    // Spawn and despawn to create a "hole"
    let e1 = world.spawn((Position(10), RenderTag));
    world.despawn(e1);

    // Spawn a new entity - it should recycle the index
    let e2 = world.spawn((Position(20), RenderTag));
    assert_eq!(e1.index, e2.index);
    assert_ne!(e1.generation, e2.generation);

    // Query should only find the new entity
    let mut query = world.query::<(&Position, &RenderTag)>();
    let (p, _) = query.next().unwrap();
    assert_eq!(p.0, 20);
    assert!(query.next().is_none());

    // Verify bitset was cleared and set correctly
    {
        let spatial_bitset = &world.storage.domain_bitsets[SemanticDomain::Spatial.index()];
        assert!(spatial_bitset.is_set(e2.index));
    }
}

#[test]
fn test_transversal_sparse_join() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    // Create a sparse situation:
    // Domain A (Spatial) has many entities.
    // Domain B (Render) has very few.
    for i in 0..100 {
        world.spawn(Position(i));
    }

    // Only 2 entities have both
    world.spawn((Position(1000), RenderTag));
    world.spawn((Position(2000), RenderTag));

    // Another 50 in Domain B only
    for _ in 0..50 {
        world.spawn(RenderTag);
    }

    // Query for both: the denser domain drives, and the bitset intersection
    // skips the other's missing rows either way.
    let results: Vec<_> = world
        .query::<(&Position, &RenderTag)>()
        .map(|(p, _)| p.0)
        .collect();

    assert_eq!(results.len(), 2);
    assert!(results.contains(&1000));
    assert!(results.contains(&2000));
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "tests spawn threads to test concurrency"
)]
fn test_transversal_concurrency() {
    use std::sync::Arc;

    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);

    for i in 0..1000 {
        if i % 2 == 0 {
            world.spawn((Position(i), RenderTag));
        } else {
            world.spawn(Position(i));
        }
    }

    // Wrap World in Arc for sharing (note: query is &self, so it should be Send/Sync)
    let world = Arc::new(world);
    let mut handles = Vec::new();

    for _ in 0..8 {
        let world_clone = world.clone();
        handles.push(std::thread::spawn(move || {
            let count = world_clone.query::<(&Position, &RenderTag)>().count();
            assert_eq!(count, 500);
        }));
    }

    for handle in handles {
        handle.join().unwrap();
    }
}

#[test]
fn test_get_many_mut() {
    let mut world = World::default();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);

    let e1 = world.spawn((Position(10), Velocity(1)));
    let e2 = world.spawn((Position(20), Velocity(2)));
    let e3 = world.spawn(Position(30));

    // Success case: disjoint entities
    {
        let [p1, p2] = world.get_many_mut::<Position, 2>([e1, e2]);
        assert_eq!(p1.as_ref().unwrap().0, 10);
        assert_eq!(p2.as_ref().unwrap().0, 20);

        p1.unwrap().0 += 100;
        p2.unwrap().0 += 200;
    }
    assert_eq!(world.get::<Position>(e1).unwrap().0, 110);
    assert_eq!(world.get::<Position>(e2).unwrap().0, 220);

    // Failure case: duplicate IDs
    {
        let [p1, p2] = world.get_many_mut::<Position, 2>([e1, e1]);
        assert!(p1.is_none());
        assert!(p2.is_none());
    }

    // Mixed case: one missing component
    {
        let [p1, p2] = world.get_many_mut::<Velocity, 2>([e1, e3]);
        assert!(p1.is_some());
        assert!(p2.is_none()); // e3 only has Position
    }

    // Case: invalid EntityId
    {
        use khora_core::ecs::entity::EntityId;
        let invalid_id = EntityId {
            index: 999,
            generation: 0,
        };
        let [p1] = world.get_many_mut::<Position, 1>([invalid_id]);
        assert!(p1.is_none());
    }
}

// --- DOMAIN CHANGE EPOCHS ---

#[test]
fn world_instances_have_unique_ids() {
    let a = World::new();
    let b = World::new();
    assert_ne!(a.instance_id(), b.instance_id());
}

#[test]
fn spawn_moves_only_the_spawned_domains() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);

    let spatial = world.domain_epoch(SemanticDomain::Spatial);
    let render = world.domain_epoch(SemanticDomain::Render);

    world.spawn(Position(1));

    assert!(
        world.domain_epoch(SemanticDomain::Spatial) > spatial,
        "spawn must move the spawned component's domain"
    );
    assert_eq!(
        world.domain_epoch(SemanticDomain::Render),
        render,
        "spawn must not move unrelated domains"
    );
}

#[test]
fn despawn_moves_the_entity_domains() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    let entity = world.spawn(Position(1));
    // The clock moves past the setup, so the change below carries a later
    // tick than the rows it finds.
    world.end_run();

    let spatial = world.domain_epoch(SemanticDomain::Spatial);
    assert!(world.despawn(entity));
    assert!(world.domain_epoch(SemanticDomain::Spatial) > spatial);
}

#[test]
fn add_and_remove_component_move_that_component_domain() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);
    let entity = world.spawn(Position(1));

    let render = world.domain_epoch(SemanticDomain::Render);
    world
        .add_component(entity, RenderTag)
        .expect("add_component");
    let after_add = world.domain_epoch(SemanticDomain::Render);
    assert!(after_add > render, "add_component must move the epoch");
    // The clock moves past the setup, so the change below carries a later
    // tick than the rows it finds.
    world.end_run();

    world
        .remove_component::<RenderTag>(entity)
        .expect("remove_component");
    assert!(
        world.domain_epoch(SemanticDomain::Render) > after_add,
        "remove_component must move the epoch"
    );
}

/// Handing out `&mut` is not a write: neither `get` nor a `get_mut` whose
/// guard is only read moves the domain epoch; a write through it does.
#[test]
fn get_mut_without_a_write_leaves_the_domain_epoch() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    let entity = world.spawn(Position(1));
    // The clock moves past the setup, so a write from here on carries a
    // later tick than the rows it finds.
    world.end_run();

    let baseline = world.domain_epoch(SemanticDomain::Spatial);
    assert!(world.get::<Position>(entity).is_some());
    assert_eq!(
        world.domain_epoch(SemanticDomain::Spatial),
        baseline,
        "shared access must not move the epoch"
    );

    assert!(world.get_mut::<Position>(entity).is_some());
    assert_eq!(
        world.domain_epoch(SemanticDomain::Spatial),
        baseline,
        "mutable access that writes nothing must not move the epoch"
    );

    if let Some(mut position) = world.get_mut::<Position>(entity) {
        position.0 = 2;
    }
    assert!(
        world.domain_epoch(SemanticDomain::Spatial) > baseline,
        "a write through the guard must move the epoch"
    );
}

#[test]
fn set_component_moves_the_domain() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    let entity = world.spawn(Position(1));
    // The clock moves past the setup, so a write from here on carries a
    // later tick than the rows it finds.
    world.end_run();

    let baseline = world.domain_epoch(SemanticDomain::Spatial);
    assert!(world.set_component(entity, Position(2)));
    assert!(world.domain_epoch(SemanticDomain::Spatial) > baseline);
}

/// A mutable query moves the epoch of the domains it wrote, never of a
/// domain it only handed out `&mut` access to, nor of a read-only term's.
#[test]
fn mutable_query_moves_only_the_domains_it_wrote() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<RenderTag>(SemanticDomain::Render);
    let entity = world.spawn(Position(1));
    world
        .add_component(entity, RenderTag)
        .expect("add_component");
    // The clock moves past the setup, so a write from here on carries a
    // later tick than the rows it finds.
    world.end_run();

    let spatial = world.domain_epoch(SemanticDomain::Spatial);
    let render = world.domain_epoch(SemanticDomain::Render);

    // `&Position` is a read-only term; only `&mut RenderTag` may write, and
    // a query that is only counted writes nothing.
    let _ = world.query_mut::<(&Position, &mut RenderTag)>().count();

    assert_eq!(
        world.domain_epoch(SemanticDomain::Spatial),
        spatial,
        "read-only query terms must not move their domain"
    );
    assert_eq!(
        world.domain_epoch(SemanticDomain::Render),
        render,
        "`&mut` query terms that write nothing must not move their domain"
    );

    for (_, mut tag) in world.query_mut::<(&Position, &mut RenderTag)>() {
        *tag = RenderTag;
    }
    assert_eq!(
        world.domain_epoch(SemanticDomain::Spatial),
        spatial,
        "read-only query terms must not move their domain"
    );
    assert!(
        world.domain_epoch(SemanticDomain::Render) > render,
        "a write through a `&mut` query term must move its domain"
    );
}

#[test]
fn read_only_query_does_not_move_the_domain_epoch() {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.spawn(Position(1));
    // The clock moves past the setup, so a write from here on carries a
    // later tick than the rows it finds.
    world.end_run();

    let baseline = world.domain_epoch(SemanticDomain::Spatial);
    let _ = world.query::<&Position>().count();
    assert_eq!(world.domain_epoch(SemanticDomain::Spatial), baseline);
}

// --- Multi-domain despawn ---
//
// A bundle over two domains has a row in a page of each: a despawn swap-removes both, and
// another entity takes the place left in each.

/// Registers `Position`/`Velocity` (Spatial) and `RenderId` (Render) so a single
/// bundle spans two domains.
fn multi_domain_world() -> World {
    let mut world = World::new();
    world.register_component::<Position>(SemanticDomain::Spatial);
    world.register_component::<Velocity>(SemanticDomain::Spatial);
    world.register_component::<RenderId>(SemanticDomain::Render);
    world
}

#[test]
fn despawn_first_preserves_multi_domain_survivor() {
    let mut world = multi_domain_world();

    let a = world.spawn((Position(1), RenderId(10)));
    let b = world.spawn((Position(2), RenderId(20)));

    assert!(world.despawn(a));

    // The survivor must keep both its Spatial and Render data.
    assert_eq!(
        world.get::<Position>(b).copied(),
        Some(Position(2)),
        "survivor lost its Spatial component"
    );
    assert_eq!(
        world.get::<RenderId>(b).copied(),
        Some(RenderId(20)),
        "survivor lost its Render component"
    );

    // The despawned entity must be fully gone.
    assert!(world.get::<Position>(a).is_none());
    assert!(world.get::<RenderId>(a).is_none());

    // Queries in both domains see exactly the survivor.
    assert_eq!(world.query::<&Position>().count(), 1);
    assert_eq!(world.query::<&RenderId>().count(), 1);
}

#[test]
fn despawn_last_preserves_multi_domain_survivor() {
    let mut world = multi_domain_world();

    let a = world.spawn((Position(1), RenderId(10)));
    let b = world.spawn((Position(2), RenderId(20)));

    // Despawning the last row exercises the "nothing moved" branch.
    assert!(world.despawn(b));

    assert_eq!(world.get::<Position>(a).copied(), Some(Position(1)));
    assert_eq!(world.get::<RenderId>(a).copied(), Some(RenderId(10)));
    assert!(world.get::<Position>(b).is_none());
    assert!(world.get::<RenderId>(b).is_none());

    assert_eq!(world.query::<&Position>().count(), 1);
    assert_eq!(world.query::<&RenderId>().count(), 1);

    // Despawning the remaining entity empties the page cleanly.
    assert!(world.despawn(a));
    assert_eq!(world.query::<&Position>().count(), 0);
    assert_eq!(world.query::<&RenderId>().count(), 0);
}

#[test]
fn despawn_middle_of_three_preserves_both_survivors() {
    let mut world = multi_domain_world();

    let a = world.spawn((Position(1), RenderId(10)));
    let b = world.spawn((Position(2), RenderId(20)));
    let c = world.spawn((Position(3), RenderId(30)));

    // Removing the middle row swap-moves `c` into `b`'s slot across both domains.
    assert!(world.despawn(b));

    assert_eq!(world.get::<Position>(a).copied(), Some(Position(1)));
    assert_eq!(world.get::<RenderId>(a).copied(), Some(RenderId(10)));
    assert_eq!(world.get::<Position>(c).copied(), Some(Position(3)));
    assert_eq!(world.get::<RenderId>(c).copied(), Some(RenderId(30)));

    assert!(world.get::<Position>(b).is_none());
    assert!(world.get::<RenderId>(b).is_none());

    assert_eq!(world.query::<&Position>().count(), 2);
    assert_eq!(world.query::<&RenderId>().count(), 2);
}

#[test]
fn despawn_with_asymmetric_pages_preserves_all_domains() {
    let mut world = multi_domain_world();

    // `x` lives only in the Spatial domain; `a` and `b` span Spatial + Render.
    // The Spatial and Render pages therefore hold different entity sets, so the
    // swap-remove moves a *different* entity in each page.
    let x = world.spawn(Position(7));
    let a = world.spawn((Position(1), RenderId(10)));
    let b = world.spawn((Position(2), RenderId(20)));

    assert!(world.despawn(a));

    // `b` intact in both domains.
    assert_eq!(world.get::<Position>(b).copied(), Some(Position(2)));
    assert_eq!(world.get::<RenderId>(b).copied(), Some(RenderId(20)));

    // The Spatial-only entity is untouched.
    assert_eq!(world.get::<Position>(x).copied(), Some(Position(7)));

    assert!(world.get::<Position>(a).is_none());
    assert!(world.get::<RenderId>(a).is_none());

    assert_eq!(world.query::<&Position>().count(), 2);
    assert_eq!(world.query::<&RenderId>().count(), 1);
}

#[test]
fn respawn_after_despawn_reuses_slot_without_corrupting_survivor() {
    let mut world = multi_domain_world();

    let a = world.spawn((Position(1), RenderId(10)));
    let b = world.spawn((Position(2), RenderId(20)));

    assert!(world.despawn(a));

    // Re-spawn into the freed page slot.
    let c = world.spawn((Position(3), RenderId(30)));

    // The survivor of the despawn is still intact across both domains.
    assert_eq!(world.get::<Position>(b).copied(), Some(Position(2)));
    assert_eq!(world.get::<RenderId>(b).copied(), Some(RenderId(20)));

    // The new entity has its own correct data.
    assert_eq!(world.get::<Position>(c).copied(), Some(Position(3)));
    assert_eq!(world.get::<RenderId>(c).copied(), Some(RenderId(30)));

    assert_eq!(world.query::<&Position>().count(), 2);
    assert_eq!(world.query::<&RenderId>().count(), 2);
}

#[test]
fn despawn_multi_domain_moves_every_domain_epoch() {
    let mut world = multi_domain_world();

    let a = world.spawn((Position(1), RenderId(10)));
    let _b = world.spawn((Position(2), RenderId(20)));

    // The clock moves past the setup, so the change below carries a later
    // tick than the rows it finds.
    world.end_run();
    let spatial = world.domain_epoch(SemanticDomain::Spatial);
    let render = world.domain_epoch(SemanticDomain::Render);

    assert!(world.despawn(a));

    assert!(
        world.domain_epoch(SemanticDomain::Spatial) > spatial,
        "despawn must move the Spatial epoch"
    );
    assert!(
        world.domain_epoch(SemanticDomain::Render) > render,
        "despawn must move the Render epoch"
    );
}

// --- Page compaction (orphan-row reclamation) ---
//
// A migration leaves the old row in place. `World::run_compaction` reclaims the rows no
// live entity references and repairs the location of a survivor it moves.

/// `multi_domain_world` + a second Render component so a migration
/// (`add_component`) can move an entity between Render pages, and a marker beside it.
fn compaction_world() -> World {
    let mut world = multi_domain_world(); // Position/Velocity (Spatial), RenderId (Render)
    world.register_component::<RenderLayer>(SemanticDomain::Render);
    world.register_component::<RenderTag>(SemanticDomain::Render);
    world
}

/// Total physical rows across every page — equals the number of live
/// `(entity, domain)` occupancies once all orphans are reclaimed.
fn total_rows(world: &World) -> usize {
    world.storage.pages.iter().map(|p| p.entities.len()).sum()
}

#[test]
fn compaction_reclaims_the_dead_row_of_a_migration() {
    let mut world = compaction_world();

    // Single-domain (Render) entity in its own page {RenderId}. Adding another
    // Render component migrates the whole signature to a new page, leaving the
    // old row dead (nothing references it).
    let e = world.spawn(RenderId(10));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");

    // The query is already correct (orphan rows are skipped) but the dead row
    // still occupies storage.
    assert_eq!(world.query::<&RenderId>().count(), 1);
    assert_eq!(
        total_rows(&world),
        2,
        "orphan row present before compaction"
    );

    let compacted = world.run_compaction(16);
    assert!(compacted >= 1, "the dirty page must be compacted");

    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(10)));
    assert_eq!(world.query::<&RenderId>().count(), 1);
    assert_eq!(total_rows(&world), 1, "the dead row was reclaimed");
}

/// `entity`'s row in `domain`, which it must have.
fn row_of(
    world: &World,
    entity: khora_core::ecs::entity::EntityId,
    domain: SemanticDomain,
) -> crate::ecs::PageIndex {
    clean_pages::location(world, entity, domain).expect("the entity has components in the domain")
}

#[test]
fn compaction_repoints_a_moved_survivor_in_its_domain_alone() {
    let mut world = compaction_world();

    let a = world.spawn((Position(1), RenderId(10)));
    let b = world.spawn((Position(2), RenderId(20)));
    let place_left = row_of(&world, a, SemanticDomain::Render);
    let spatial = [a, b].map(|entity| row_of(&world, entity, SemanticDomain::Spatial));

    // `a` leaves its Render row; its Spatial one stays where it is.
    world.add_component(a, RenderLayer(1)).expect("migrate a");

    let _ = world.run_compaction(16);

    // `b` was swap-moved into the place `a` left in Render, and moved nowhere else.
    assert_eq!(row_of(&world, b, SemanticDomain::Render), place_left);
    assert_eq!(
        [a, b].map(|entity| row_of(&world, entity, SemanticDomain::Spatial)),
        spatial
    );
    assert_eq!(world.get::<Position>(b).copied(), Some(Position(2)));
    assert_eq!(world.get::<RenderId>(b).copied(), Some(RenderId(20)));
    assert_eq!(world.get::<Position>(a).copied(), Some(Position(1)));
    assert_eq!(world.get::<RenderId>(a).copied(), Some(RenderId(10)));

    assert_eq!(world.query::<&Position>().count(), 2);
    assert_eq!(world.query::<&RenderId>().count(), 2);
}

#[test]
fn a_migrated_multi_domain_entity_keeps_one_row_per_domain_once_compacted() {
    let mut world = compaction_world();

    // A component added in a domain the entity is already in: its row there migrates.
    let e = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");

    while world.run_compaction(16) > 0 {}

    assert_ne!(
        row_of(&world, e, SemanticDomain::Spatial).page_id,
        row_of(&world, e, SemanticDomain::Render).page_id,
        "each domain has pages of its own"
    );
    assert_eq!(
        total_rows(&world),
        2,
        "the row left behind is gone, one per domain stays"
    );
    assert_eq!(world.get::<Position>(e).copied(), Some(Position(1)));
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(10)));
}

#[test]
fn compaction_moves_its_pages_domain_only_when_a_row_is_removed() {
    let mut world = compaction_world();
    let e = world.spawn(RenderId(10));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    // The add dirties the Render page. The clock moves past the setup, so the change below
    // carries a later tick than the rows it finds.
    world.end_run();

    let render_before = world.domain_epoch(SemanticDomain::Render);
    let spatial_before = world.domain_epoch(SemanticDomain::Spatial);

    assert_eq!(world.run_compaction(16), 1);

    assert!(
        world.domain_epoch(SemanticDomain::Render) > render_before,
        "removing a Render-page row must move the Render epoch"
    );
    assert_eq!(
        world.domain_epoch(SemanticDomain::Spatial),
        spatial_before,
        "a Render-only page must not move the Spatial epoch"
    );

    // A second pass has no dirty pages — a no-op that moves nothing.
    let render_after = world.domain_epoch(SemanticDomain::Render);
    assert_eq!(world.run_compaction(16), 0);
    assert_eq!(world.domain_epoch(SemanticDomain::Render), render_after);
}

#[test]
fn run_compaction_respects_budget_and_drains_dirty_pages() {
    let mut world = compaction_world();

    // Two distinct dirty pages (different archetypes → different source pages).
    let a = world.spawn(Position(1)); // Spatial page {Position}
    let b = world.spawn(RenderId(2)); // Render page {RenderId}
    world.add_component(a, Velocity(3)).expect("add_component");
    world
        .add_component(b, RenderLayer(1))
        .expect("add_component");

    // A budget of 1 compacts one page per call and leaves the rest queued.
    assert_eq!(world.run_compaction(1), 1);
    assert_eq!(world.run_compaction(1), 1);
    assert_eq!(world.run_compaction(1), 0, "dirty set drained");
}

#[test]
fn churn_then_compaction_leaves_no_orphan_rows() {
    let mut world = compaction_world();

    let entities: Vec<_> = (0..8).map(|i| world.spawn(RenderId(i))).collect();
    for &e in &entities {
        world
            .add_component(e, RenderLayer(1))
            .expect("add_component");
    }

    while world.run_compaction(16) > 0 {}

    // Every live entity now occupies exactly one Render row; no orphans linger.
    assert_eq!(total_rows(&world), entities.len());
    for (i, &e) in entities.iter().enumerate() {
        assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(i as i32)));
    }
}

#[test]
fn emptied_page_slot_is_recycled() {
    let mut world = compaction_world();

    // Churn a single-domain cohort so its shared spawn page empties out.
    let es: Vec<_> = (0..4).map(|i| world.spawn(RenderId(i))).collect();
    for &e in &es {
        world
            .add_component(e, RenderLayer(1))
            .expect("add_component");
    }
    while world.run_compaction(16) > 0 {}

    let pages_before = world.storage.pages.len();

    // The emptied {RenderId} page slot is free. A brand-new archetype must
    // recycle it rather than grow the pages vec.
    let p = world.spawn(Position(1));
    assert_eq!(
        world.storage.pages.len(),
        pages_before,
        "a freed page slot must be recycled, not appended"
    );

    // The recycled page serves its new occupant correctly, and prior data is intact.
    assert_eq!(world.get::<Position>(p).copied(), Some(Position(1)));
    for (i, &e) in es.iter().enumerate() {
        assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(i as i32)));
    }
}

#[cfg(test)]
mod script_domain_migration_tests {
    use crate::ecs::components::{GlobalTransform, Transform};
    use crate::ecs::{
        ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
        SemanticDomain, World,
    };
    use khora_core::math::Vec3;
    use khora_core::script::ScriptValue;

    /// **Adding a component in a domain the entity does not yet occupy** migrates it cleanly.
    ///
    /// The trap is `copy_row_between` reading past the end of the source column. The component
    /// is declared in `Script`, on an entity holding Spatial and Render components already.
    #[test]
    fn a_late_domain_component_migrates_cleanly() {
        let mut world = World::new();

        // Several entities first, so the pages hold more than one row and an
        // off-by-one has somewhere to go wrong.
        for _ in 0..12 {
            let filler = world.spawn((Transform::default(), GlobalTransform::default()));
            let _ = filler;
        }

        let hover = world
            .register_runtime_component(RuntimeComponentDecl {
                name: "Hover".to_owned(),
                domain: SemanticDomain::Script,
                provenance: ComponentProvenance::Authored,
                resumable: false,
                layout: PackedLayout::new(vec![PackedField {
                    name: "height".to_owned(),
                    kind: FieldKind::Float,
                    default: ScriptValue::Float(0.0),
                }])
                .expect("a valid layout"),
            })
            .expect("`Hover` registers");

        let entity = world.spawn((Transform::default(), GlobalTransform::default()));
        world
            .add_runtime_component(
                entity,
                hover,
                &ScriptValue::Struct(vec![("height".to_owned(), ScriptValue::Float(1.5))]),
            )
            .expect("`Hover` attaches");

        let row = world.row(entity, hover);
        assert!(row.is_some(), "the component did not survive the migration");
        assert_eq!(
            row.and_then(|row| row.field(0)),
            Some(ScriptValue::Float(1.5))
        );
        assert!(
            world.get::<Transform>(entity).is_some(),
            "the components it already had must survive too"
        );
    }

    /// **A marker added and removed every frame keeps the page's columns in step.**
    ///
    /// `Teleported` is one: whoever moves an entity adds it, and the physics sync removes it
    /// in the same frame.
    #[test]
    fn a_marker_added_and_removed_repeatedly_keeps_rows_in_step() {
        use crate::ecs::components::Teleported;

        let mut world = World::new();
        let mut entities = Vec::new();
        for _ in 0..12 {
            entities.push(world.spawn((Transform::default(), GlobalTransform::default())));
        }
        let subject = entities[5];

        for round in 0..3 {
            let _ = world.add_component(subject, Teleported);
            assert!(
                world.get::<Teleported>(subject).is_some(),
                "round {round}: the marker did not land"
            );
            let _ = world.remove_component::<Teleported>(subject);
            assert!(
                world.get::<Teleported>(subject).is_none(),
                "round {round}: the marker did not leave"
            );
            assert!(
                world.get::<Transform>(subject).is_some(),
                "round {round}: the entity lost a component it never gave up"
            );
        }
    }

    /// **The frame loop's shape: a component added and removed every frame, then compacted.**
    ///
    /// Each add abandons a row that compaction later reclaims; no entity may keep a row index
    /// into a page compaction has shortened.
    #[test]
    fn add_remove_and_compaction_keep_every_row_index_true() {
        use crate::ecs::components::Name;

        let mut world = World::new();
        let mut entities = Vec::new();
        for i in 0..13 {
            entities.push(world.spawn((
                Transform::from_translation(Vec3::new(i as f32, 0.0, 0.0)),
                GlobalTransform::default(),
            )));
        }
        let subject = entities[7];

        for round in 0..6 {
            let _ = world.add_component(subject, Name::new("moving"));
            let _ = world.remove_component::<Name>(subject);
            // What `EcsMaintenance` does at the end of every tick.
            world.run_compaction(8);

            for (i, entity) in entities.iter().enumerate() {
                assert!(
                    world.get::<Transform>(*entity).is_some(),
                    "round {round}: entity {i} lost its Transform"
                );
                assert!(
                    world.get::<GlobalTransform>(*entity).is_some(),
                    "round {round}: entity {i} lost its GlobalTransform"
                );
            }
        }
    }
}

// --- Dead migration orphans vs. `remove_from_page` ---
//
// A same-domain migration leaves the old row in its source page until compaction, and
// `despawn` leaves it holding the dead entity's id. Removing another row of the page swaps
// the dead orphan into the hole; its owner has no live metadata to patch.

#[test]
fn compaction_after_despawn_skips_dead_orphan_owner() {
    let mut world = compaction_world();
    let a = world.spawn(RenderId(1));
    let b = world.spawn(RenderId(2));
    world
        .add_component(a, RenderLayer(1))
        .expect("add_component");
    world
        .add_component(b, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(b));

    // The {RenderId} page holds [a_orphan, b_orphan]; removing a's orphan
    // swaps b's dead orphan into row 0.
    world.run_compaction(usize::MAX);

    assert_eq!(total_rows(&world), 1, "only a's live row remains");
    assert_eq!(world.get::<RenderId>(a).copied(), Some(RenderId(1)));
    assert_eq!(world.get::<RenderLayer>(a).copied(), Some(RenderLayer(1)));
}

#[test]
fn despawn_neighbour_of_dead_orphan_does_not_panic() {
    let mut world = compaction_world();
    let a = world.spawn(RenderId(1));
    let b = world.spawn(RenderId(2));
    world
        .add_component(b, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(b));

    // Removing a's row (row 0) swaps b's dead orphan (last row) into it.
    assert!(world.despawn(a));

    while world.run_compaction(16) > 0 {}
    assert_eq!(total_rows(&world), 0, "every row was dead");
}

#[test]
fn dead_orphan_swap_leaves_recycled_index_untouched() {
    let mut world = compaction_world();
    let a = world.spawn(RenderId(1));
    let b = world.spawn(RenderId(2));
    world
        .add_component(b, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(b));

    // `c` recycles b's index with a newer generation, in another page. The
    // orphan's stored id (old generation) must not resolve to c's metadata.
    let c = world.spawn(Position(3));
    assert_eq!(c.index, b.index);
    assert_ne!(c.generation, b.generation);

    assert!(world.despawn(a));
    assert_eq!(world.get::<Position>(c).copied(), Some(Position(3)));

    while world.run_compaction(16) > 0 {}
    assert_eq!(total_rows(&world), 1, "only c's live row remains");
    assert_eq!(world.get::<Position>(c).copied(), Some(Position(3)));
}

#[test]
fn compaction_repoints_live_row_of_orphan_owner_in_same_page() {
    let mut world = compaction_world();
    // Add then remove a component: the entity migrates away and back into the
    // same {RenderId} page, which now holds [e_orphan, e_live].
    let e = world.spawn(RenderId(1));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    world
        .remove_component::<RenderLayer>(e)
        .expect("remove_component");

    // Removing e's orphan (row 0) moves e's own live row into it; e's
    // metadata must follow even though the removed row carries the same id.
    while world.run_compaction(16) > 0 {}

    assert_eq!(total_rows(&world), 1);
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(1)));
    assert_eq!(world.get::<RenderLayer>(e), None);
    assert!(world.despawn(e));
    assert_eq!(total_rows(&world), 0);
}

// --- Orphans vs. multi-domain entities, recycled indices, churn ---

#[test]
fn multi_domain_entity_migrating_back_is_repointed_on_neighbour_despawn() {
    let mut world = compaction_world();
    let x = world.spawn((Position(0), RenderId(0)));
    let e = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    world
        .remove_component::<RenderLayer>(e)
        .expect("remove_component");
    // Spatial = [x, e], Render = [x, e_orphan, e_live].

    // Despawning x moves e's live row into row 0 of each page: both locations must
    // follow, although e also owns the orphan at row 1 of the Render one.
    let places_left =
        [SemanticDomain::Spatial, SemanticDomain::Render].map(|domain| row_of(&world, x, domain));
    assert!(world.despawn(x));
    assert_eq!(
        [SemanticDomain::Spatial, SemanticDomain::Render].map(|domain| row_of(&world, e, domain)),
        places_left
    );
    assert_eq!(world.get::<Position>(e).copied(), Some(Position(1)));
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(10)));
    assert_eq!(world.query::<&Position>().count(), 1);
    assert_eq!(world.query::<&RenderId>().count(), 1);

    while world.run_compaction(16) > 0 {}
    assert_eq!(total_rows(&world), 2, "one row in each domain");
    assert_eq!(world.get::<Position>(e).copied(), Some(Position(1)));
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(10)));
    assert!(world.despawn(e));
    assert_eq!(total_rows(&world), 0);
}

#[test]
fn despawn_entity_whose_orphans_share_its_page() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn(RenderId(1));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    world
        .remove_component::<RenderLayer>(e)
        .expect("remove_component");
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    world
        .remove_component::<RenderLayer>(e)
        .expect("remove_component");
    let x = world.spawn(RenderId(2));
    // {RenderId} page = [e_orph, e_orph, e_live, x]; despawn e while its own
    // orphans share the page with its live row and a live neighbour.
    assert!(world.despawn(e));
    assert_eq!(world.get::<RenderId>(x).copied(), Some(RenderId(2)));
    let ids: Vec<EntityId> = world
        .query::<(EntityId, &RenderId)>()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, vec![x], "only x is live");

    while world.run_compaction(1) > 0 {}
    assert_eq!(total_rows(&world), 1);
    assert_eq!(world.get::<RenderId>(x).copied(), Some(RenderId(2)));
}

#[test]
fn recycled_index_in_same_page_as_dead_orphan() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let a = world.spawn(RenderId(1));
    let b = world.spawn(RenderId(2));
    world
        .add_component(b, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(b));
    // c recycles b's index and lands in the SAME {RenderId} page as b's orphan.
    let c = world.spawn(RenderId(3));
    assert_eq!(c.index, b.index);
    // Page = [a, b_orph(old gen), c(new gen)].
    assert!(world.despawn(a)); // moves c into row 0
    assert_eq!(world.get::<RenderId>(c).copied(), Some(RenderId(3)));
    let ids: Vec<EntityId> = world
        .query::<(EntityId, &RenderId)>()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, vec![c]);

    while world.run_compaction(16) > 0 {}
    assert_eq!(total_rows(&world), 1);
    assert_eq!(world.get::<RenderId>(c).copied(), Some(RenderId(3)));
    assert!(world.get::<RenderId>(b).is_none());
}

/// Deterministic model-based churn: spawn / add / remove / despawn /
/// `remove_component_domain` / budget-1 compaction, checked after every step.
#[test]
fn model_based_churn_with_partial_compaction() {
    use khora_core::ecs::entity::EntityId;
    use std::collections::HashMap;

    #[derive(Clone, Copy, Debug)]
    struct Model {
        id: i32,
        pos: Option<i32>,
        layered: bool,
    }

    let mut world = compaction_world();
    let mut live: Vec<(EntityId, Model)> = Vec::new();
    let mut dead: Vec<EntityId> = Vec::new();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    let mut counter = 0i32;

    for step in 0..3000 {
        let op = next() % 8;
        match op {
            0 | 1 => {
                counter += 1;
                let e = if next() % 2 == 0 {
                    world.spawn(RenderId(counter))
                } else {
                    world.spawn((Position(counter), RenderId(counter)))
                };
                let pos = world.get::<Position>(e).map(|p| p.0);
                live.push((
                    e,
                    Model {
                        id: counter,
                        pos,
                        layered: false,
                    },
                ));
            }
            2 | 3 if !live.is_empty() => {
                let i = next() % live.len();
                let (e, m) = &mut live[i];
                if m.layered {
                    world.remove_component::<RenderLayer>(*e).expect("remove");
                    m.layered = false;
                } else {
                    world.add_component(*e, RenderLayer(1)).expect("add");
                    m.layered = true;
                }
            }
            4 if !live.is_empty() => {
                let i = next() % live.len();
                let (e, _) = live.swap_remove(i);
                assert!(world.despawn(e), "step {step}: despawn live");
                dead.push(e);
            }
            5 if !live.is_empty() => {
                let i = next() % live.len();
                let (e, m) = &mut live[i];
                if m.pos.is_some() {
                    assert!(world.remove_component_domain::<Position>(*e).is_some());
                    m.pos = None;
                }
            }
            _ => {
                world.run_compaction(1);
            }
        }

        for (e, m) in &live {
            assert_eq!(
                world.get::<RenderId>(*e).map(|r| r.0),
                Some(m.id),
                "step {step}: RenderId of {e:?}"
            );
            assert_eq!(
                world.get::<RenderLayer>(*e).is_some(),
                m.layered,
                "step {step}: RenderLayer of {e:?}"
            );
            assert_eq!(
                world.get::<Position>(*e).map(|p| p.0),
                m.pos,
                "step {step}: Position of {e:?}"
            );
        }
        for d in &dead {
            assert!(
                world.get::<RenderId>(*d).is_none(),
                "step {step}: dead {d:?}"
            );
        }
        let mut seen: HashMap<EntityId, i32> = HashMap::new();
        for (id, r) in world.query::<(EntityId, &RenderId)>() {
            assert!(
                seen.insert(id, r.0).is_none(),
                "step {step}: duplicate row for {id:?}"
            );
        }
        assert_eq!(seen.len(), live.len(), "step {step}: RenderId query count");
        for (e, m) in &live {
            assert_eq!(seen.get(e), Some(&m.id), "step {step}: query value {e:?}");
        }
        let layered = live.iter().filter(|(_, m)| m.layered).count();
        assert_eq!(
            world.query::<(&RenderId, &RenderLayer)>().count(),
            layered,
            "step {step}: layered count"
        );
        let with_pos = live.iter().filter(|(_, m)| m.pos.is_some()).count();
        assert_eq!(
            world.query::<&Position>().count(),
            with_pos,
            "step {step}: Position count"
        );
    }

    while world.run_compaction(16) > 0 {}
    let with_pos = live.iter().filter(|(_, m)| m.pos.is_some()).count();
    assert_eq!(
        total_rows(&world),
        live.len() + with_pos,
        "after drain, a Render row each and a Spatial one for those with a Position"
    );
    for (e, m) in &live {
        assert_eq!(world.get::<RenderId>(*e).map(|r| r.0), Some(m.id));
    }
}

// --- Transversal (cross-domain) queries skip migration orphans ---
//
// The Transversal path drives from the driver domain's pages, so it skips rows that are not
// the entity's live row there (a duplicate item) and rows of a dead entity (a recycled index
// would resolve to the new entity's data).

#[test]
fn transversal_query_skips_migration_orphan() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    let rows: Vec<(EntityId, i32, i32)> = world
        .query::<(EntityId, &Position, &RenderId)>()
        .map(|(id, p, r)| (id, p.0, r.0))
        .collect();
    assert_eq!(rows, vec![(e, 1, 10)]);
}

#[test]
fn transversal_query_skips_dead_orphan_with_recycled_index() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let a = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(a, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(a));
    let c = world.spawn((Position(3), RenderId(30)));
    assert_eq!(c.index, a.index);
    let rows: Vec<(EntityId, i32, i32)> = world
        .query::<(EntityId, &Position, &RenderId)>()
        .map(|(id, p, r)| (id, p.0, r.0))
        .collect();
    assert_eq!(rows, vec![(c, 3, 30)]);
}

#[test]
fn transversal_query_mut_skips_migration_orphan() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    let mut seen = Vec::new();
    for (id, mut p, mut r) in world.query_mut::<(EntityId, &mut Position, &mut RenderId)>() {
        p.0 += 1;
        r.0 += 1;
        seen.push(id);
    }
    assert_eq!(seen, vec![e]);
    // Incremented exactly once — a duplicate item would have aliased and
    // incremented the live components twice.
    assert_eq!(world.get::<Position>(e).copied(), Some(Position(2)));
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(11)));
}

#[test]
fn transversal_query_mut_skips_dead_orphan_with_recycled_index() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let a = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(a, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(a));
    let c = world.spawn((Position(3), RenderId(30)));
    assert_eq!(c.index, a.index);
    let mut seen = Vec::new();
    for (id, mut p, mut r) in world.query_mut::<(EntityId, &mut Position, &mut RenderId)>() {
        p.0 += 1;
        r.0 += 1;
        seen.push(id);
    }
    assert_eq!(seen, vec![c]);
    assert_eq!(world.get::<Position>(c).copied(), Some(Position(4)));
    assert_eq!(world.get::<RenderId>(c).copied(), Some(RenderId(31)));
}

#[test]
fn transversal_query_with_optional_term_skips_migration_orphan() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    let rows: Vec<(EntityId, i32, bool)> = world
        .query::<(EntityId, &Position, &RenderId, Option<&RenderLayer>)>()
        .map(|(id, p, _, tag)| (id, p.0, tag.is_some()))
        .collect();
    assert_eq!(rows, vec![(e, 1, true)]);
}

#[test]
fn transversal_query_with_without_filter_skips_dead_orphan() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let a = world.spawn((Position(1), RenderId(10)));
    world
        .add_component(a, RenderLayer(1))
        .expect("add_component");
    assert!(world.despawn(a));
    let c = world.spawn((Position(3), RenderId(30)));
    assert_eq!(c.index, a.index);
    let rows: Vec<(EntityId, i32)> = world
        .query::<(EntityId, &Position, &RenderId, Without<Velocity>)>()
        .map(|(id, p, _, _)| (id, p.0))
        .collect();
    assert_eq!(rows, vec![(c, 3)]);
}

// --- Transversal path: driver choice, remove/repeated migrations, optional terms ---

/// The domain that drives `Q` on `world` as it is.
fn driver_of<Q: crate::ecs::query::WorldQuery>(world: &World) -> Option<SemanticDomain> {
    let walk = world.query_walk(
        &Q::type_ids(),
        &Q::without_type_ids(),
        &Q::optional_type_ids(),
    );
    walk.driver_domain
}

#[test]
fn transversal_query_skips_orphan_with_render_driver() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    // More `Position`s than `RenderId`s: the Render part matches fewer rows.
    for i in 0..20 {
        world.spawn(Position(100 + i));
    }
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    assert_eq!(
        driver_of::<(EntityId, &Position, &RenderId)>(&world),
        Some(SemanticDomain::Render)
    );
    let rows: Vec<(EntityId, i32, i32)> = world
        .query::<(EntityId, &Position, &RenderId)>()
        .map(|(id, p, r)| (id, p.0, r.0))
        .collect();
    assert_eq!(rows, vec![(e, 1, 10)]);
}

#[test]
fn transversal_query_skips_orphan_with_spatial_driver() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    // More `RenderId`s than `Position`s: the Spatial part matches fewer rows.
    for i in 0..20 {
        world.spawn(RenderId(100 + i));
    }
    world
        .add_component(e, RenderLayer(1))
        .expect("add_component");
    assert_eq!(
        driver_of::<(EntityId, &Position, &RenderId)>(&world),
        Some(SemanticDomain::Spatial)
    );
    let rows: Vec<(EntityId, i32, i32)> = world
        .query::<(EntityId, &Position, &RenderId)>()
        .map(|(id, p, r)| (id, p.0, r.0))
        .collect();
    assert_eq!(rows, vec![(e, 1, 10)]);
}

#[test]
fn transversal_query_skips_remove_component_orphan() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10), RenderLayer(1)));
    world
        .remove_component::<RenderLayer>(e)
        .expect("remove_component");
    let rows: Vec<(EntityId, i32, i32)> = world
        .query::<(EntityId, &Position, &RenderId)>()
        .map(|(id, p, r)| (id, p.0, r.0))
        .collect();
    assert_eq!(rows, vec![(e, 1, 10)]);
}

#[test]
fn transversal_query_mut_after_repeated_migrations_yields_once() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    // add -> remove -> add: two orphans in two different pages, none compacted.
    world.add_component(e, RenderLayer(1)).expect("add 1");
    world.remove_component::<RenderLayer>(e).expect("remove");
    world.add_component(e, RenderLayer(1)).expect("add 2");
    let mut seen = Vec::new();
    for (id, mut p, mut r) in world.query_mut::<(EntityId, &mut Position, &mut RenderId)>() {
        p.0 += 1;
        r.0 += 1;
        seen.push(id);
    }
    assert_eq!(seen, vec![e]);
    assert_eq!(world.get::<Position>(e).copied(), Some(Position(2)));
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(11)));
}

#[test]
fn transversal_optional_same_domain_term_keeps_entity_lacking_it() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    // `e` has no Velocity (Spatial, same domain as Position).
    let e = world.spawn((Position(1), RenderId(10)));
    let rows: Vec<(EntityId, bool)> = world
        .query::<(EntityId, &Position, &RenderId, Option<&Velocity>)>()
        .map(|(id, _, _, v)| (id, v.is_some()))
        .collect();
    assert_eq!(rows, vec![(e, false)]);
}

#[test]
fn transversal_optional_other_domain_term_keeps_entity_lacking_it() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    world.register_component::<NonCopyableComponent>(SemanticDomain::Audio);
    // `e` has no row at all in the Audio domain.
    let e = world.spawn((Position(1), RenderId(10)));
    let rows: Vec<(EntityId, bool)> = world
        .query::<(
            EntityId,
            &Position,
            &RenderId,
            Option<&NonCopyableComponent>,
        )>()
        .map(|(id, _, _, n)| (id, n.is_some()))
        .collect();
    assert_eq!(rows, vec![(e, false)]);
}

#[test]
fn transversal_query_mut_optional_mut_term_keeps_entity_lacking_it() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn((Position(1), RenderId(10)));
    let rows: Vec<(EntityId, bool)> = world
        .query_mut::<(EntityId, &mut Position, &RenderId, Option<&mut Velocity>)>()
        .map(|(id, _, _, v)| (id, v.is_some()))
        .collect();
    assert_eq!(rows, vec![(e, false)]);
}

// --- Component-less queries & cross-domain `Without` (Native mode) ---

#[test]
fn entity_id_only_query_skips_orphans_and_dead_entities() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let a = world.spawn(RenderId(10));
    world
        .add_component(a, RenderLayer(1))
        .expect("add_component");
    let ids: Vec<EntityId> = world.query::<EntityId>().collect();
    assert_eq!(ids, vec![a], "orphan row yielded a duplicate id");
    assert!(world.despawn(a));
    let ids: Vec<EntityId> = world.query::<EntityId>().collect();
    assert!(ids.is_empty(), "dead entity yielded: {ids:?}");
}

#[test]
fn native_without_filter_sees_component_in_other_domain_page() {
    let mut world = compaction_world();
    let e = world.spawn(Position(1));
    world.add_component(e, RenderTag).expect("add_component");
    let n = world.query::<(&Position, Without<RenderTag>)>().count();
    assert_eq!(n, 0, "entity with RenderTag passed Without<RenderTag>");
}

/// Spawns `bundled`, a `Position` and a `RenderId` at once, then `grown`, a `Position`
/// given a `RenderTag` after: two entities over Spatial and Render.
fn bundled_and_grown_world() -> (
    World,
    khora_core::ecs::entity::EntityId,
    khora_core::ecs::entity::EntityId,
) {
    let mut world = compaction_world();
    let bundled = world.spawn((Position(1), RenderId(10)));
    let grown = world.spawn(Position(2));
    world
        .add_component(grown, RenderTag)
        .expect("add_component");
    (world, bundled, grown)
}

#[test]
fn entity_id_only_query_yields_each_multi_domain_entity_once() {
    use khora_core::ecs::entity::EntityId;
    let (world, bundled, grown) = bundled_and_grown_world();
    let mut ids: Vec<EntityId> = world.query::<EntityId>().collect();
    ids.sort_by_key(|id| id.index);
    assert_eq!(ids, vec![bundled, grown]);
}

#[test]
fn entity_id_only_query_mut_yields_each_entity_once() {
    use khora_core::ecs::entity::EntityId;
    let (mut world, bundled, grown) = bundled_and_grown_world();
    let mut ids: Vec<EntityId> = world.query_mut::<EntityId>().collect();
    ids.sort_by_key(|id| id.index);
    assert_eq!(ids, vec![bundled, grown]);
}

#[test]
fn component_less_without_filter_checks_every_domain() {
    use khora_core::ecs::entity::EntityId;
    let (world, bundled, _grown) = bundled_and_grown_world();
    let ids: Vec<EntityId> = world
        .query::<(EntityId, Without<RenderTag>)>()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ids, vec![bundled], "grown carries RenderTag");
}

#[test]
fn component_less_option_term_reads_the_entity_live_row() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let spatial = world.spawn(Position(7));
    let render_only = world.spawn(RenderId(3));
    let mut rows: Vec<(EntityId, Option<i32>)> = world
        .query::<(EntityId, Option<&Position>)>()
        .map(|(id, p)| (id, p.map(|p| p.0)))
        .collect();
    rows.sort_by_key(|(id, _)| id.index);
    assert_eq!(rows, vec![(spatial, Some(7)), (render_only, None)]);
}

#[test]
fn component_less_query_mut_writes_through_option_term() {
    let (mut world, bundled, grown) = bundled_and_grown_world();
    for (_, pos) in world.query_mut::<(khora_core::ecs::entity::EntityId, Option<&mut Position>)>()
    {
        if let Some(mut pos) = pos {
            pos.0 += 100;
        }
    }
    assert_eq!(world.get::<Position>(bundled).map(|p| p.0), Some(101));
    assert_eq!(world.get::<Position>(grown).map(|p| p.0), Some(102));
}

#[test]
fn native_without_filter_keeps_entities_lacking_the_component() {
    use khora_core::ecs::entity::EntityId;
    let (world, bundled, _grown) = bundled_and_grown_world();
    let ids: Vec<EntityId> = world
        .query::<(EntityId, &Position, Without<RenderTag>)>()
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(ids, vec![bundled]);
}

#[test]
fn native_query_mut_without_filter_sees_component_in_other_domain_page() {
    let (mut world, _bundled, _grown) = bundled_and_grown_world();
    let n = world
        .query_mut::<(&mut Position, Without<RenderTag>)>()
        .count();
    assert_eq!(n, 1, "only the bundled entity lacks RenderTag");
}

// --- Edge cases: entity scans, foreign `Without`, `Option` joins ---

#[test]
fn entity_scan_yields_componentless_entity_once_then_not_after_despawn() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let empty = world.spawn(());
    let ids: Vec<EntityId> = world.query::<EntityId>().collect();
    assert_eq!(ids, vec![empty]);
    assert!(world.despawn(empty));
    let ids: Vec<EntityId> = world.query::<EntityId>().collect();
    assert!(
        ids.is_empty(),
        "dead component-less entity yielded: {ids:?}"
    );
}

#[test]
fn entity_scan_yields_entity_stripped_of_every_component() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let e = world.spawn(Position(1));
    world.remove_component::<Position>(e).expect("remove");
    let ids: Vec<EntityId> = world.query::<EntityId>().collect();
    assert_eq!(ids, vec![e]);
    let rows: Vec<(EntityId, Option<i32>)> = world
        .query::<(EntityId, Option<&Position>)>()
        .map(|(id, p)| (id, p.map(|p| p.0)))
        .collect();
    assert_eq!(rows, vec![(e, None)]);
}

#[test]
fn entity_scan_yields_recycled_index_with_live_generation() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let a = world.spawn(Position(1));
    assert!(world.despawn(a));
    let b = world.spawn(Position(2));
    assert_eq!(a.index, b.index);
    assert_ne!(a.generation, b.generation);
    let ids: Vec<EntityId> = world.query::<EntityId>().collect();
    assert_eq!(ids, vec![b]);
}

#[test]
fn native_without_same_and_foreign_domain_combined() {
    use khora_core::ecs::entity::EntityId;
    let (mut world, bundled, _grown) = bundled_and_grown_world();
    let plain = world.spawn(Position(3));
    let _moving = world.spawn((Position(4), Velocity(1)));
    let mut ids: Vec<EntityId> = world
        .query::<(EntityId, &Position, Without<Velocity>, Without<RenderTag>)>()
        .map(|(id, ..)| id)
        .collect();
    ids.sort_by_key(|id| id.index);
    assert_eq!(ids, vec![bundled, plain]);
}

#[test]
fn native_multiple_foreign_withouts() {
    use khora_core::ecs::entity::EntityId;
    let (mut world, _bundled, _grown) = bundled_and_grown_world();
    let plain = world.spawn(Position(3));
    let mut ids: Vec<EntityId> = world
        .query::<(EntityId, &Position, Without<RenderTag>, Without<RenderId>)>()
        .map(|(id, ..)| id)
        .collect();
    ids.sort_by_key(|id| id.index);
    assert_eq!(
        ids,
        vec![plain],
        "bundled has RenderId, grown has RenderTag"
    );
}

#[test]
fn native_without_unregistered_type_excludes_nothing() {
    let (world, _bundled, _grown) = bundled_and_grown_world();
    let n = world
        .query::<(&Position, Without<NonCopyableComponent>)>()
        .count();
    assert_eq!(n, 2);
}

#[test]
fn plan_cache_shared_between_filtered_and_unfiltered_queries() {
    let (world, _bundled, _grown) = bundled_and_grown_world();
    assert_eq!(world.query::<&Position>().count(), 2);
    assert_eq!(world.query::<(&Position, Without<RenderTag>)>().count(), 1);
    assert_eq!(world.query::<&Position>().count(), 2);
    assert_eq!(world.query::<(&Position, Without<RenderTag>)>().count(), 1);
}

#[test]
fn native_without_tracks_foreign_component_removal_and_migration() {
    use khora_core::ecs::entity::EntityId;
    let (mut world, bundled, grown) = bundled_and_grown_world();
    // Migrate grown's Render row (the one left behind had the tag alone): still excluded.
    world.add_component(grown, RenderId(5)).expect("add");
    let ids: Vec<EntityId> = world
        .query::<(EntityId, &Position, Without<RenderTag>)>()
        .map(|(id, ..)| id)
        .collect();
    assert_eq!(ids, vec![bundled]);
    // Drop RenderTag: grown now passes, even though orphan rows still hold it.
    world.remove_component::<RenderTag>(grown).expect("remove");
    let mut ids: Vec<EntityId> = world
        .query::<(EntityId, &Position, Without<RenderTag>)>()
        .map(|(id, ..)| id)
        .collect();
    ids.sort_by_key(|id| id.index);
    assert_eq!(ids, vec![bundled, grown]);
}

#[test]
fn entity_scan_after_a_bundled_component_is_removed() {
    use khora_core::ecs::entity::EntityId;
    let (mut world, bundled, _grown) = bundled_and_grown_world();
    world.remove_component::<RenderId>(bundled).expect("remove");
    let rows: Vec<(EntityId, bool)> = world
        .query::<(EntityId, Option<&RenderId>)>()
        .map(|(id, r)| (id, r.is_some()))
        .filter(|(id, _)| *id == bundled)
        .collect();
    assert_eq!(rows, vec![(bundled, false)]);
    assert!(world
        .query::<(EntityId, Without<RenderId>)>()
        .any(|(id, _)| id == bundled));
}

#[test]
fn transversal_option_term_in_domain_entity_lacks() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    world.register_component::<NonCopyableComponent>(SemanticDomain::Audio);
    let e = world.spawn((Position(1), RenderId(2)));
    let rows: Vec<(EntityId, bool)> = world
        .query::<(
            EntityId,
            &Position,
            &RenderId,
            Option<&NonCopyableComponent>,
        )>()
        .map(|(id, _, _, n)| (id, n.is_some()))
        .collect();
    assert_eq!(rows, vec![(e, false)]);
}

#[test]
fn native_option_term_reads_foreign_domain_row() {
    let (world, _bundled, _grown) = bundled_and_grown_world();
    let mut rows: Vec<(i32, bool)> = world
        .query::<(&Position, Option<&RenderTag>)>()
        .map(|(p, t)| (p.0, t.is_some()))
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        vec![(1, false), (2, true)],
        "grown's RenderTag not seen"
    );
}

#[test]
fn native_query_mut_option_term_writes_foreign_domain_row() {
    let mut world = compaction_world();
    let e = world.spawn(Position(1));
    world.add_component(e, RenderId(10)).expect("add");
    for (_, r) in world.query_mut::<(&mut Position, Option<&mut RenderId>)>() {
        if let Some(mut r) = r {
            r.0 += 1;
        }
    }
    assert_eq!(world.get::<RenderId>(e).map(|r| r.0), Some(11));
}

#[test]
fn native_option_term_in_driver_domain_reads_the_driver_row() {
    let mut world = compaction_world();
    world.spawn(Position(1));
    let moving = world.spawn(Position(2));
    world.add_component(moving, Velocity(5)).expect("add");
    let mut rows: Vec<(i32, Option<i32>)> = world
        .query::<(&Position, Option<&Velocity>)>()
        .map(|(p, v)| (p.0, v.map(|v| v.0)))
        .collect();
    rows.sort();
    assert_eq!(rows, vec![(1, None), (2, Some(5))]);
}

#[test]
fn native_foreign_option_term_skips_orphan_rows() {
    let mut world = compaction_world();
    let e = world.spawn(Position(1));
    world.add_component(e, RenderId(10)).expect("add");
    // Migrates the Spatial row, leaving an orphan in the {Position} page.
    world.add_component(e, Velocity(3)).expect("add");
    let rows: Vec<(i32, Option<i32>)> = world
        .query::<(&Position, Option<&RenderId>)>()
        .map(|(p, r)| (p.0, r.map(|r| r.0)))
        .collect();
    assert_eq!(
        rows,
        vec![(1, Some(10))],
        "orphan row duplicated the entity"
    );
}

// --- Native foreign `Option` terms: layouts, aliasing, filters, epochs ---

#[test]
fn native_foreign_option_reads_the_live_row_not_the_one_left_behind() {
    let mut world = compaction_world();
    let bundled = world.spawn((Position(1), RenderId(10)));
    // Migrates its Render row out of its page, which keeps a stale RenderId(10).
    world.add_component(bundled, RenderLayer(1)).expect("add");
    world.get_mut::<RenderId>(bundled).expect("render id").0 = 20;
    let rows: Vec<(i32, Option<i32>)> = world
        .query::<(&Position, Option<&RenderId>)>()
        .map(|(p, r)| (p.0, r.map(|r| r.0)))
        .collect();
    assert_eq!(rows, vec![(1, Some(20))]);
}

#[test]
fn native_foreign_option_and_without_keep_entity_whose_bundled_component_was_removed() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let bundled = world.spawn((Position(1), RenderTag));
    world
        .remove_component::<RenderTag>(bundled)
        .expect("remove");
    let rows: Vec<(EntityId, bool)> = world
        .query::<(EntityId, &Position, Option<&RenderId>, Without<RenderTag>)>()
        .map(|(id, _, r, _)| (id, r.is_some()))
        .collect();
    assert_eq!(rows, vec![(bundled, false)], "its RenderTag was removed");
}

#[test]
fn native_unregistered_driver_with_registered_option_yields_nothing() {
    // An unregistered component cannot be stored — the spawn is
    // refused — so a query driven by one finds no row, and does not panic
    // over the registered `Option` term beside it.
    let mut world = World::new();
    world.register_component::<RenderId>(SemanticDomain::Render);
    assert!(world.try_spawn(Position(1)).is_err());
    world.spawn(RenderId(2));
    let rows: Vec<(i32, bool)> = world
        .query::<(&Position, Option<&RenderId>)>()
        .map(|(p, r)| (p.0, r.is_some()))
        .collect();
    assert_eq!(rows, vec![]);
}

#[test]
fn native_query_mut_and_foreign_option_mut_of_a_bundle_both_write() {
    let mut world = compaction_world();
    let bundled = world.spawn((Position(1), RenderId(10)));
    for (mut p, r) in world.query_mut::<(&mut Position, Option<&mut RenderId>)>() {
        p.0 += 1;
        if let Some(mut r) = r {
            r.0 += 1;
        }
    }
    assert_eq!(world.get::<Position>(bundled).copied(), Some(Position(2)));
    assert_eq!(world.get::<RenderId>(bundled).copied(), Some(RenderId(11)));
}

#[test]
fn native_query_mut_with_every_kind_of_term_writes_each_entity_once() {
    use khora_core::ecs::entity::EntityId;
    let mut world = compaction_world();
    let bundled = world.spawn((Position(1), Velocity(0), RenderId(10)));
    let grown = world.spawn((Position(2), Velocity(0)));
    world.add_component(grown, RenderId(20)).expect("add");
    let tagged = world.spawn((Position(3), Velocity(0)));
    world.add_component(tagged, RenderTag).expect("add");
    let bare = world.spawn((Position(4), Velocity(0)));
    // Leaves orphan rows in the Spatial and Render pages of `grown`.
    world.register_component::<NonCopyableComponent>(SemanticDomain::Spatial);
    world
        .add_component(grown, NonCopyableComponent("n".into()))
        .expect("add");
    let e = world.spawn(Position(9));
    world.add_component(e, Velocity(0)).expect("add");
    world.add_component(e, RenderId(90)).expect("add");
    world.add_component(e, RenderTag).expect("add");
    // The clock moves past the setup, so a write from here on carries a
    // later tick than the rows it finds.
    world.end_run();

    let render_before = world.domain_epoch(SemanticDomain::Render);
    let mut seen: Vec<EntityId> = Vec::new();
    for (id, p, mut v, r, _) in world.query_mut::<(
        EntityId,
        &Position,
        &mut Velocity,
        Option<&mut RenderId>,
        Without<RenderTag>,
    )>() {
        seen.push(id);
        v.0 += p.0;
        if let Some(mut r) = r {
            r.0 += 1;
        }
    }
    assert!(world.domain_epoch(SemanticDomain::Render) > render_before);
    seen.sort_by_key(|id| id.index);
    assert_eq!(seen, vec![bundled, grown, bare]);
    assert_eq!(world.get::<Velocity>(bundled).copied(), Some(Velocity(1)));
    assert_eq!(world.get::<Velocity>(grown).copied(), Some(Velocity(2)));
    assert_eq!(world.get::<Velocity>(tagged).copied(), Some(Velocity(0)));
    assert_eq!(world.get::<Velocity>(bare).copied(), Some(Velocity(4)));
    assert_eq!(world.get::<RenderId>(bundled).copied(), Some(RenderId(11)));
    assert_eq!(world.get::<RenderId>(grown).copied(), Some(RenderId(21)));
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(90)));
}

#[test]
fn native_query_mut_foreign_option_skips_orphans_after_repeated_migrations() {
    let mut world = compaction_world();
    let e = world.spawn(Position(1));
    world.add_component(e, RenderId(10)).expect("add");
    world.add_component(e, Velocity(1)).expect("add");
    world.remove_component::<Velocity>(e).expect("remove");
    world.add_component(e, Velocity(2)).expect("add");
    world.add_component(e, RenderLayer(1)).expect("add");
    world.remove_component::<RenderLayer>(e).expect("remove");
    let mut hits = 0;
    for (_, r) in world.query_mut::<(&Position, Option<&mut RenderId>)>() {
        hits += 1;
        if let Some(mut r) = r {
            r.0 += 1;
        }
    }
    assert_eq!(hits, 1);
    assert_eq!(world.get::<RenderId>(e).copied(), Some(RenderId(11)));
}

#[test]
fn native_same_domain_and_foreign_option_terms_together() {
    let mut world = compaction_world();
    world.spawn(Position(1));
    let a = world.spawn((Position(2), Velocity(5)));
    world.add_component(a, RenderId(7)).expect("add");
    world.spawn((Position(3), RenderId(8)));
    let mut rows: Vec<(i32, Option<i32>, Option<i32>)> = world
        .query::<(&Position, Option<&Velocity>, Option<&RenderId>)>()
        .map(|(p, v, r)| (p.0, v.map(|v| v.0), r.map(|r| r.0)))
        .collect();
    rows.sort();
    assert_eq!(
        rows,
        vec![(1, None, None), (2, Some(5), Some(7)), (3, None, Some(8))]
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Default, khora_macros::Component)]
#[component(no_serializable, layout = "soa")]
struct SoaSpeed {
    x: f32,
}

#[test]
fn native_soa_term_with_foreign_option_reads_both() {
    use crate::ecs::Soa;
    let mut world = compaction_world();
    world.register_component::<SoaSpeed>(SemanticDomain::Spatial);
    world.spawn(SoaSpeed { x: 1.0 });
    let split = world.spawn(SoaSpeed { x: 2.0 });
    world.add_component(split, RenderId(20)).expect("add");
    world.spawn((SoaSpeed { x: 3.0 }, RenderId(30)));
    let mut rows: Vec<(i32, Option<i32>)> = world
        .query::<(Soa<SoaSpeed>, Option<&RenderId>)>()
        .map(|(s, r)| (s.x as i32, r.map(|r| r.0)))
        .collect();
    rows.sort();
    assert_eq!(rows, vec![(1, None), (2, Some(20)), (3, Some(30))]);
}
