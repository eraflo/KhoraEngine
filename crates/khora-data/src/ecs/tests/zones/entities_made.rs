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

//! Whose an entity made without a maker is, and how many each zone holds.

use khora_core::lane::OutputDeck;
use khora_core::Runtime;

use super::*;
use crate::ecs::systems::script_systems::singleton_id;
use crate::ecs::tests::runtime_components::declare;
use crate::ecs::{DataSystemRegistration, ScriptRole, SystemContext, Tick};
use crate::scene::{apply, capture_world, prepare, Identity};

#[test]
fn a_new_world_has_no_zone() {
    let mut world = World::new();
    assert_eq!(world.active_zone(), None);
    assert_eq!(world.zones().count(), 0);
    let entity = world.spawn(Transform::identity());
    assert_eq!(world.zone_of(entity), None);
}

/// By every way an entity comes to be.
#[test]
fn an_entity_made_with_no_maker_goes_to_the_active_zone() {
    let (mut world, _) = empty_world();
    for active in [Some(zone(1)), None, Some(zone(2))] {
        world.set_active_zone(active);
        assert_eq!(world.active_zone(), active);
        let reserved = world.reserver().reserve();
        assert!(world.spawn_at(reserved, (Position(1), RenderId(1))));
        let held = world.reserve_entity();
        assert!(world.spawn_reserved(held));
        let freed = world.spawn(Position(2));
        assert!(world.despawn(freed));
        let made = [
            ("a spawn", world.spawn((Position(3), RenderId(3)))),
            ("a spawn of nothing", world.spawn(())),
            ("a spawn at a reserved id", reserved),
            ("a reserved id brought to life", held),
        ];
        for (how, entity) in made {
            assert_eq!(world.zone_of(entity), active, "{how}, {active:?} active");
        }
    }
    assert_eq!(
        world.zones().collect::<Vec<_>>(),
        [(zone(1), 4), (zone(2), 4)]
    );
}

/// The zone active as it lands says it, not the one active as it was read.
#[test]
fn what_a_load_brings_goes_to_the_active_zone() {
    let mut level = World::new();
    let house = level.spawn((Transform::identity(), Name::new("house")));
    let door = level.spawn((Transform::identity(), Name::new("door")));
    let marker = level.spawn(());
    assert!(level.set_parent(door, Some(house)));
    for entity in [house, door, marker] {
        level.mark_authored(entity).expect("alive");
    }
    let record = capture_world(&level).expect("captured");

    let mut world = World::new();
    world.set_active_zone(Some(zone(1)));
    let prepared = prepare(&mut world, record.clone()).expect("prepared");
    world.set_active_zone(Some(zone(2)));
    let brought = prepared.commit(&mut world, Identity::Keep).entities;
    assert_eq!(brought.len(), 3);
    for (_, entity) in brought {
        assert_eq!(world.zone_of(entity), Some(zone(2)));
    }
    world.set_active_zone(None);
    apply(&mut world, &record, Identity::Fresh).expect("loaded");
    assert_eq!(world.zones().collect::<Vec<_>>(), [(zone(2), 3)]);
    assert_eq!(world.entity_count(), 6);
}

/// It would leave with the zone, and its state with it.
#[test]
fn the_entity_of_a_script_system_is_the_games() {
    let mut world = World::new();
    let system = declare(
        &mut world,
        "Regeneration",
        SemanticDomain::Script,
        Vec::new(),
    );
    let role = ScriptRole::System {
        module: "game/health.erg".to_owned(),
        order: 0,
    };
    world.set_script_role(system, Some(role));
    world.set_declared_by(system, Some("game/health.erg".to_owned()));
    world.set_active_zone(Some(zone(1)));

    let mut systems = inventory::iter::<DataSystemRegistration>.into_iter();
    let keeper = systems.find(|system| system.name == "script_systems");
    let context = SystemContext {
        since: Tick(0),
        resumed: false,
        scope: None,
    };
    let run = keeper.expect("registered").run;
    run(
        &mut world,
        &Runtime::default(),
        &mut OutputDeck::new(),
        context,
    );

    let entity = world.entity_with_id(singleton_id("Regeneration"));
    let entity = entity.expect("the system has its entity");
    assert_eq!(world.zone_of(entity), None);
}

#[test]
fn zones_counts_what_each_holds() {
    let (mut world, cast) = empty_world();
    let zones = |world: &World| world.zones().collect::<Vec<_>>();
    // Made in the order opposite to theirs: they are listed sorted.
    let second = settle(&mut world, &cast, Some(zone(2)));
    let first = settle(&mut world, &cast, Some(zone(1)));
    settle(&mut world, &cast, None);
    let whole = HOUSEHOLD;
    assert_eq!(zones(&world), [(zone(1), whole), (zone(2), whole)]);

    let nothing = first[13];
    assert!(world.despawn(nothing), "one that held no component");
    assert!(world.despawn(second[4]));
    assert!(!world.despawn(second[4]), "dead once");
    assert_eq!(zones(&world), [(zone(1), whole - 1), (zone(2), whole - 1)]);

    // A tree of five, then one that holds nothing.
    assert!(world.move_to_zone(first[0], Some(zone(3))));
    assert!(world.move_to_zone(second[13], Some(zone(3))));
    assert_eq!(
        zones(&world),
        [(zone(1), whole - 6), (zone(2), whole - 2), (zone(3), 6)]
    );

    assert_eq!(world.despawn_subtree(first[0]), 5);
    assert!(world.despawn(second[13]));
    let left = [(zone(1), whole - 6), (zone(2), whole - 2)];
    assert_eq!(zones(&world), left, "one that holds no one is not listed");

    for entity in &first {
        world.move_to_zone(*entity, None);
    }
    assert_eq!(zones(&world), [(zone(2), whole - 2)]);
    assert_zones_agree(&world, "in the end");
}

#[test]
fn an_entity_keeps_its_zone_as_its_components_change() {
    let (mut world, cast) = empty_world();
    world.set_zone_layout(8);
    world.set_active_zone(Some(zone(1)));
    let made: Vec<EntityId> = (0..10).map(|n| world.spawn(Position(n))).collect();
    maintain(&mut world, 1);
    world.set_active_zone(Some(zone(2)));
    let one = made[4];
    let (home, alone) = (PageGroup::Own(zone(1)), PageGroup::Shared);
    let step = |world: &World, step: &str, groups: &[(SemanticDomain, PageGroup)]| {
        assert_eq!(world.zone_of(one), Some(zone(1)), "{step}");
        for (domain, group) in groups {
            assert_eq!(page_of(world, one, *domain).0, *group, "{step}");
        }
        assert_pages_keep_their_zones(world, step);
    };
    let (spatial, render) = (SemanticDomain::Spatial, SemanticDomain::Render);
    step(&world, "spawned", &[(spatial, home)]);

    world.add_component(one, Velocity(4)).expect("new");
    step(&world, "joined a small group", &[(spatial, alone)]);
    world.add_component(one, RenderId(4)).expect("new");
    let noted = world.add_runtime_component(one, cast.note, &note_of(4));
    noted.expect("new");
    step(
        &world,
        "gained two domains",
        &[
            (spatial, alone),
            (render, alone),
            (SemanticDomain::Script, alone),
        ],
    );
    world.remove_component::<Velocity>(one).expect("held");
    step(
        &world,
        "back among its own",
        &[(spatial, home), (render, alone)],
    );
    let _ = world.remove_component_domain::<Position>(one);
    let _ = world.remove_component_domain::<RenderId>(one);
    assert!(world.remove_component_by_key(one, cast.note));
    step(&world, "with nothing left", &[]);
    world.add_component(one, Position(40)).expect("new");
    step(&world, "placed again", &[(spatial, home)]);
}
