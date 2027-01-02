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

//! A zone taken out of its world, all at once, and put back as it was.

use super::*;
use crate::ecs::tests::photo::sharing::parted;
use crate::ecs::tests::runtime_components::declare;
use crate::ecs::tests::sheets::random_play::{assert_told, told};
use crate::ecs::{Changed, Tick, WorldPhoto};
use crate::scene::{apply, capture_world, prepare, Identity};

#[test]
fn a_zone_taken_out_and_put_in_is_the_same() {
    for rows in LAYOUTS {
        let Town {
            mut world, first, ..
        } = town(rows);
        let context = format!("{rows} rows");
        let before = Seen::of(&world);
        world.set_active_zone(Some(zone(1)));

        let out = world.take_zone_out(zone(1));
        assert_eq!(out.zone(), zone(1));
        assert_eq!((out.len(), out.is_empty()), (HOUSEHOLD, false));
        assert_eq!(entities_of(&out), first, "{context}: who left");
        for (entity, id) in out.entities() {
            assert_eq!(before.beings[&number(entity)].0, id, "{context}");
            assert!(!world.contains(entity), "{context}: {entity:?} is out");
            assert_eq!(world.zone_of(entity), None);
            assert_eq!(world.entity_with_id(id), None);
            assert_eq!(world.persistent_id(entity), None);
            assert_eq!(world.get::<Position>(entity), None);
            assert!(!world.despawn(entity), "{context}: {entity:?}");
        }
        let left = before.clone().without(&first);
        assert_eq!(Seen::of(&world), left, "{context}: those who stay");
        assert_eq!(world.active_zone(), Some(zone(1)), "it stays active");
        assert_zones_agree(&world, &context);
        assert_pages_keep_their_zones(&world, &context);

        put_in(&mut world, out);
        assert_eq!(Seen::of(&world), before, "{context}: put back");
        assert_eq!(world.active_zone(), Some(zone(1)));
        assert_zones_agree(&world, &context);
        assert_pages_keep_their_zones(&world, &context);
        maintain(&mut world, 4);
        assert_eq!(Seen::of(&world), before, "{context}: maintained since");
        assert_grouped_by_size(&world, rows, &context);
    }
}

/// One domain's rows leave with their page, the other's one by one.
#[test]
fn an_entity_with_rows_on_both_sorts_of_page_leaves_whole() {
    let Town { mut world, .. } = town(8);
    world.set_active_zone(Some(zone(3)));
    let made: Vec<EntityId> = (0..12)
        .map(|n| {
            let entity = world.spawn(Position(n));
            if n < 3 {
                world.add_component(entity, RenderId(n)).expect("new");
            }
            entity
        })
        .collect();
    maintain(&mut world, 1);
    let groups = [SemanticDomain::Spatial, SemanticDomain::Render]
        .map(|domain| page_of(&world, made[1], domain).0);
    assert_eq!(groups, [PageGroup::Own(zone(3)), PageGroup::Shared]);

    let before = Seen::of(&world);
    let out = world.take_zone_out(zone(3));
    assert_eq!(entities_of(&out), made);
    assert_eq!(Seen::of(&world), before.clone().without(&made));
    put_in(&mut world, out);
    assert_eq!(Seen::of(&world), before);
}

/// The second time, it holds only what was made in it since.
#[test]
fn a_zone_taken_out_twice_leaves_twice() {
    for rows in LAYOUTS {
        let Town { mut world, .. } = town(rows);
        let before = Seen::of(&world);
        let whole = world.take_zone_out(zone(1));
        let without = Seen::of(&world);
        let empty = world.take_zone_out(zone(1));
        assert_eq!(empty.zone(), zone(1));
        assert_eq!((empty.len(), empty.is_empty()), (0, true));
        assert_eq!(empty.entities().count(), 0);
        assert_eq!(Seen::of(&world), without, "nothing was left to take");
        put_in(&mut world, empty);
        assert_eq!(Seen::of(&world), without, "nor to put in");

        world.set_active_zone(Some(zone(1)));
        let late = world.spawn((Position(70), RenderId(70)));
        let later = world.take_zone_out(zone(1));
        assert_eq!(entities_of(&later), [late]);
        put_in(&mut world, whole);
        assert_eq!(Seen::of(&world), before, "the first back, the second out");
        put_in(&mut world, later);
        assert_eq!(world.get::<Position>(late), Some(&Position(70)));
        assert_eq!(world.zone_of(late), Some(zone(1)));
        assert_eq!(Seen::of(&world).without(&[late]), before, "both back");
        assert_zones_agree(&world, "both back");
        assert_pages_keep_their_zones(&world, "both back");
    }
}

/// Fails if an observer that last looked at `since` is told of an entity of `spared`.
///
/// Read of the components that are watched: the others are told of a page at a time.
#[track_caller]
fn assert_not_told(world: &World, since: Tick, spared: &[EntityId], note: ComponentKey) {
    let mut changed: Vec<EntityId> = world
        .query::<(EntityId, Changed<Position>)>()
        .since(since)
        .map(|(entity, ())| entity)
        .collect();
    changed.extend(world.holders_changed_since(note, since));
    changed.retain(|entity| spared.contains(entity));
    assert_eq!(changed, [], "told of an entity of another zone");
}

#[test]
fn a_zone_taken_out_reads_as_despawned() {
    for rows in LAYOUTS {
        let Town {
            mut world,
            cast,
            game,
            first,
            second,
        } = town(rows);
        let context = format!("{rows} rows");
        // Held in zone 1 alone.
        let badge = declare(&mut world, "Badge", SemanticDomain::Physics, Vec::new());
        let given = world.add_runtime_component(first[0], badge, &ScriptValue::Unit);
        given.expect("new");
        let since = world.begin_run();
        world.end_run();
        let orders: Vec<(u32, Vec<EntityId>, u64)> = (world.storage.pages.iter().enumerate())
            .map(|(id, page)| (id as u32, page.entities.clone(), page.order()))
            .collect();

        let mut out = None;
        assert_told(&mut world, &context, |world| {
            out = Some(world.take_zone_out(zone(1)));
        });

        let staying = [game, second].concat();
        assert_not_told(&world, since, &staying, cast.note);
        assert_eq!(world.holders(badge), [], "{context}: found by its key");
        assert_eq!(world.holders(cast.note).len(), 12, "{context}");
        let naming = world.storage.pages_naming_all(std::slice::from_ref(&badge));
        assert_eq!(naming.count(), 0, "{context}: a page still names it");
        for (id, rows, order) in orders {
            let page = &world.storage.pages[id as usize];
            let same = page.entities == rows;
            let moved = page.order() != order;
            assert!(same || moved, "{context}: page {id} lost rows unsaid");
        }
        drop(out);
    }
}

#[test]
fn a_zone_put_in_reads_as_written() {
    for rows in LAYOUTS {
        let Town {
            mut world,
            cast,
            game,
            first,
            second,
        } = town(rows);
        let context = format!("{rows} rows");
        let out = world.take_zone_out(zone(1));
        for _ in 0..3 {
            world.begin_run();
            world.end_run();
        }
        let since = world.begin_run();
        world.end_run();

        assert_told(&mut world, &context, |world| put_in(world, out));

        let staying = [game, second].concat();
        assert_not_told(&world, since, &staying, cast.note);
        let told = told(&world, since);
        let place = std::any::type_name::<Position>().to_owned();
        for entity in &first[..10] {
            let seen = told.contains(&(*entity, place.clone()));
            assert!(seen, "{context}: {entity:?} came back unseen");
        }
    }
}

/// The address of `entity`'s `Position`, `Velocity` and `RenderId` in `world`.
#[track_caller]
fn addresses(world: &World, entity: EntityId) -> [*const (); 3] {
    let place: *const Position = world.get::<Position>(entity).expect("held");
    let speed: *const Velocity = world.get::<Velocity>(entity).expect("held");
    let render: *const RenderId = world.get::<RenderId>(entity).expect("held");
    [place.cast(), speed.cast(), render.cast()]
}

#[test]
fn taking_a_large_group_out_copies_no_other_zones_column() {
    let (mut world, cast) = empty_world();
    world.set_zone_layout(8);
    let mut people = |zone: Option<ZoneId>| -> Vec<EntityId> {
        world.set_active_zone(zone);
        (0..20)
            .map(|n| world.spawn((Position(n), Velocity(n), RenderId(n))))
            .collect()
    };
    let game = people(None);
    let first = people(Some(zone(1)));
    let second = people(Some(zone(2)));
    maintain(&mut world, 2);
    let photo: WorldPhoto = world.photo();

    let out = world.take_zone_out(zone(1));
    let staying = Cast {
        entities: [game, second].concat(),
        ..cast
    };
    assert_eq!(parted(&world, &photo, &staying), []);
    assert_eq!(photo.get::<Position>(first[3]), Some(&Position(3)));

    let taken = out.to_world();
    for entity in first {
        let (left, held) = (addresses(&taken, entity), addresses(&photo, entity));
        assert_eq!(left, held, "{entity:?}: a page of its own leaves as it is");
    }
}

/// What is no one's yet leaves with no zone: the entity a reference to nothing names, and
/// the ids a load holds.
#[test]
fn ids_held_by_a_load_stay_as_a_zone_leaves() {
    let mut level = World::new();
    for n in 0..5 {
        let house = level.spawn((Transform::identity(), Name::new(format!("house {n}"))));
        level.mark_authored(house).expect("alive");
    }
    let record = capture_world(&level).expect("captured");

    let mut world = World::new();
    world.set_active_zone(Some(zone(1)));
    apply(&mut world, &record, Identity::Fresh).expect("loaded");
    let nowhere = world.nowhere_entity().expect("reserved from the start");
    let prepared = prepare(&mut world, &record).expect("prepared");
    let held = world.reserve_entity();

    let out = world.take_zone_out(zone(1));
    assert_eq!(out.len(), 5);
    let gone = entities_of(&out);
    assert!(!gone.contains(&nowhere) && !gone.contains(&held));
    assert_eq!(world.nowhere_entity(), Some(nowhere));
    assert!(!world.contains(nowhere));

    let applied = prepared.commit(&mut world, Identity::Keep);
    assert_eq!(applied.report.entries, []);
    assert_eq!(applied.entities.len(), 5);
    for (_, entity) in &applied.entities {
        assert!(world.get::<Name>(*entity).is_some(), "{entity:?} landed");
        assert!(!gone.contains(entity) && *entity != held);
    }
    assert!(world.spawn_reserved(held));
    put_in(&mut world, out);
    assert_eq!(world.entity_count(), 11);
    assert_eq!(world.zones().collect::<Vec<_>>(), [(zone(1), 11)]);
}
