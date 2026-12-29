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

//! The zone of what a script makes: the zone of the entity whose script asked for it.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::lane::OutputDeck;
use khora_core::math::{Quaternion, Vec3};
use khora_core::script::{CommandBuffer, ComponentName, ScriptValue, WorldCommand};
use khora_core::Runtime;

use super::super::apply_script_commands;
use super::stamp_spawns::with_bullet;
use crate::ecs::{Children, SystemContext, Tick, Transform, World};
use crate::tests::zone::zone;

/// One frame of the `script_commands` system over `runtime`, its deck holding `commands`.
fn frame(world: &mut World, runtime: &Runtime, commands: CommandBuffer) {
    let mut deck = OutputDeck::new();
    *deck.slot::<CommandBuffer>() = commands;
    let context = SystemContext {
        since: Tick(0),
        resumed: false,
        scope: None,
    };
    apply_script_commands(world, runtime, &mut deck, context);
}

/// A spawn at `entity` of nothing but a place.
fn spawn(entity: EntityId) -> WorldCommand {
    WorldCommand::Spawn {
        entity,
        position: Vec3::ZERO,
        rotation: Quaternion::IDENTITY,
        components: Vec::new(),
    }
}

/// A spawn of `stamp` with its root at `entity`, given `components`.
fn spawn_stamp(
    entity: EntityId,
    stamp: AssetUUID,
    components: Vec<(ComponentName, ScriptValue)>,
) -> WorldCommand {
    WorldCommand::SpawnStamp {
        entity,
        stamp,
        position: Vec3::ZERO,
        rotation: None,
        components,
    }
}

/// Returns the zones of the root and of the part of the bullet spawned at `root`.
#[track_caller]
fn zones_of_bullet(world: &World, root: EntityId) -> [Option<ZoneId>; 2] {
    let trail = world.get::<Children>(root).expect("it has a part").0[0];
    [root, trail].map(|part| world.zone_of(part))
}

/// A world where zone 1 holds the first entity, zone 2 the second, and the game the third.
fn three_makers() -> (World, [EntityId; 3]) {
    let mut world = World::new();
    let makers = [Some(zone(1)), Some(zone(2)), None].map(|zone| {
        world.set_active_zone(zone);
        world.spawn(Transform::identity())
    });
    (world, makers)
}

/// Returns the zone of what each of `makers` spawns in one frame of `world`.
#[track_caller]
fn zones_made_by(world: &mut World, makers: &[Option<EntityId>]) -> Vec<Option<ZoneId>> {
    let mut commands = CommandBuffer::new();
    let made = makers.iter().map(|maker| {
        let entity = world.reserver().reserve();
        match maker {
            Some(maker) => commands.push_made_by(*maker, spawn(entity)),
            None => commands.push(spawn(entity)),
        }
        entity
    });
    let made: Vec<EntityId> = made.collect();
    frame(world, &Runtime::default(), commands);
    let zones = made.iter().map(|entity| {
        assert!(world.contains(*entity), "{entity:?} was spawned");
        world.zone_of(*entity)
    });
    zones.collect()
}

#[test]
fn an_entity_made_goes_to_its_makers_zone() {
    let (mut world, [first, second, game]) = three_makers();
    let makers = [Some(first), Some(second), Some(game), None];

    let expected = [Some(zone(1)), Some(zone(2)), None, None];
    assert_eq!(zones_made_by(&mut world, &makers), expected, "none active");

    // The active zone is for what no zone's entity made.
    let active = Some(zone(3));
    world.set_active_zone(active);
    let expected = [Some(zone(1)), Some(zone(2)), active, active];
    assert_eq!(zones_made_by(&mut world, &makers), expected);
    assert_eq!(world.active_zone(), active, "the frame changes it not");
}

/// Gone before the frame, whether an entity took its index since or not.
#[test]
fn an_entity_made_by_one_gone_goes_to_the_active_zone() {
    let (mut world, [first, _, _]) = three_makers();
    let active = Some(zone(3));
    world.set_active_zone(active);
    assert!(world.despawn(first));
    assert_eq!(zones_made_by(&mut world, &[Some(first)]), [active]);
    world.set_active_zone(Some(zone(2)));
    while world.spawn(()).index != first.index {}
    world.set_active_zone(active);
    assert_eq!(zones_made_by(&mut world, &[Some(first)]), [active]);
}

/// An enemy dies, then drops its loot: the loot is of the enemy's level.
#[test]
fn what_an_entity_makes_once_dead_in_the_frame_goes_to_the_zone_it_had() {
    let stamp = AssetUUID::new();
    let (runtime, _) = with_bullet(stamp);
    let (mut world, [_, second, game]) = three_makers();
    let active = Some(zone(3));
    world.set_active_zone(active);
    let [loot, bullet, of_the_game] = [(); 3].map(|()| world.reserver().reserve());
    let mut commands = CommandBuffer::new();
    for maker in [second, game] {
        commands.push_made_by(maker, WorldCommand::Despawn { entity: maker });
    }
    commands.push_made_by(second, spawn(loot));
    commands.push_made_by(second, spawn_stamp(bullet, stamp, Vec::new()));
    commands.push_made_by(game, spawn(of_the_game));
    frame(&mut world, &runtime, commands);

    assert!(!world.contains(second) && !world.contains(game));
    assert!(world.contains(loot) && world.contains(of_the_game));
    assert_eq!(world.zone_of(loot), Some(zone(2)));
    assert_eq!(zones_of_bullet(&world, bullet), [Some(zone(2)); 2]);
    assert_eq!(world.zone_of(of_the_game), active, "its maker had none");
    assert_eq!(world.active_zone(), active);
}

/// Alive, a maker is read as the spawn is applied; dead, as the frame's commands began.
#[test]
fn what_an_entity_makes_once_moved_in_the_frame_goes_to_its_new_zone() {
    for dies in [false, true] {
        let (mut world, [first, second, _]) = three_makers();
        world.set_active_zone(Some(zone(3)));
        let [before, after] = [(); 2].map(|()| world.reserver().reserve());
        let mut commands = CommandBuffer::new();
        commands.push_made_by(second, spawn(before));
        let hung = WorldCommand::SetParent {
            entity: second,
            parent: Some(first),
        };
        commands.push_made_by(second, hung);
        if dies {
            commands.push_made_by(second, WorldCommand::Despawn { entity: second });
        }
        commands.push_made_by(second, spawn(after));
        frame(&mut world, &Runtime::default(), commands);

        assert_eq!(world.contains(second), !dies);
        assert!(world.contains(before) && world.contains(after));
        assert_eq!(world.zone_of(before), Some(zone(2)), "before it moved");
        let expected = Some(zone(if dies { 2 } else { 1 }));
        assert_eq!(world.zone_of(after), expected, "dead: {dies}");
    }
}

/// What it made earlier in the frame is a maker's by then, and a parent takes a child in.
#[test]
fn an_entity_made_then_hung_elsewhere_goes_to_its_parents_zone() {
    let (mut world, [first, second, _]) = three_makers();
    let mut commands = CommandBuffer::new();
    let [made, hung] = [(); 2].map(|()| world.reserver().reserve());
    commands.push_made_by(first, spawn(made));
    commands.push_made_by(made, spawn(hung));
    frame(&mut world, &Runtime::default(), commands);
    assert_eq!(world.zone_of(hung), Some(zone(1)), "made by one just made");

    let mut commands = CommandBuffer::new();
    commands.push_made_by(
        first,
        WorldCommand::SetParent {
            entity: hung,
            parent: Some(second),
        },
    );
    frame(&mut world, &Runtime::default(), commands);
    assert_eq!(world.zone_of(hung), Some(zone(2)), "of its parent's");
    assert_eq!(world.zone_of(made), Some(zone(1)));
}

#[test]
fn every_part_of_a_stamp_made_goes_to_its_makers_zone() {
    let stamp = AssetUUID::new();
    let (runtime, _) = with_bullet(stamp);
    let (mut world, [first, _, _]) = three_makers();
    world.set_active_zone(Some(zone(3)));
    let [made, refused] = [(); 2].map(|()| world.reserver().reserve());
    let mut commands = CommandBuffer::new();
    commands.push_made_by(first, spawn_stamp(made, stamp, Vec::new()));
    let heavy = ScriptValue::Str("heavy".to_owned());
    commands.push_made_by(
        first,
        spawn_stamp(refused, stamp, vec![("RigidBody".into(), heavy)]),
    );
    frame(&mut world, &runtime, commands);

    assert!(!world.contains(refused), "a mass is a number");
    assert_eq!(zones_of_bullet(&world, made), [Some(zone(1)); 2]);
    let held: Vec<_> = world.zones().collect();
    assert_eq!(held, [(zone(1), 3), (zone(2), 1)], "nothing of the other");
}
