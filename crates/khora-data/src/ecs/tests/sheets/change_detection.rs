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
//! A wipe is a change like any other: its observers see each row it moved or wrote, and
//! nothing of what no one touched since the sheet was laid.

use super::*;
use crate::ecs::tests::page_ticks::location;
use crate::ecs::{Changed, Observer, Tick};

/// Returns the entities whose `T` changed since `since`, in entity order.
fn changed<T: Component>(world: &World, since: Tick) -> Vec<EntityId> {
    let changed = world.query::<(EntityId, Changed<T>)>().since(since);
    let mut changed: Vec<EntityId> = changed.map(|(entity, ())| entity).collect();
    changed.sort_unstable_by_key(|entity| entity.index);
    changed
}

/// Returns the entities of `cast` whose `domain` row is on the page of `entity`'s.
fn page_mates(
    world: &World,
    cast: &Cast,
    entity: EntityId,
    domain: SemanticDomain,
) -> Vec<EntityId> {
    let page = location(world, entity, domain).page_id;
    let entities = cast.entities.iter().copied();
    let mates = entities.filter(|entity| location(world, *entity, domain).page_id == page);
    mates.collect()
}

/// Ends the run in progress and returns its tick: what an observer that just ran has seen.
fn just_ran(world: &mut World) -> Tick {
    let tick = world.begin_run();
    world.end_run();
    tick
}

#[test]
fn a_wipe_shows_as_changed_the_columns_written_since_alone() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let written = cast.entities[5];
    world.end_run();
    world.get_mut::<Position>(written).expect("held").0 = 92;
    write(
        &mut world,
        cast.entities[1],
        cast.note,
        "count",
        ScriptValue::Int(91),
    )
    .expect("a count");
    let mates = page_mates(&world, &cast, written, SemanticDomain::Spatial);
    assert!(mates.len() > 1, "the premise: a page of several rows");
    assert!(mates.len() < cast.entities.len(), "and one page of several");
    let epochs = Upkeep::of(&world).epochs;
    let since = just_ran(&mut world);

    wipe(&mut world, sheet);

    assert_eq!(changed::<Position>(&world, since), mates);
    assert_eq!(changed::<Velocity>(&world, since), [], "not written");
    assert_eq!(changed::<NonCopyableComponent>(&world, since), []);
    assert_eq!(changed::<RenderId>(&world, since), []);
    assert_eq!(changed::<RenderTag>(&world, since), []);
    let noted = world.holders_changed_since(cast.note, since);
    assert!(noted.contains(&cast.entities[1]), "a script's field");
    for (domain, before) in SemanticDomain::ALL.into_iter().zip(epochs) {
        let moved = world.domain_epoch(domain) > before;
        let written = [SemanticDomain::Spatial, SemanticDomain::Script].contains(&domain);
        assert_eq!(moved, written, "{domain:?}");
    }
}

#[test]
fn a_wipe_with_nothing_changed_since_shows_no_change() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let before = Upkeep::of(&world);
    let since = just_ran(&mut world);
    wipe(&mut world, sheet);

    assert_eq!(changed::<Position>(&world, since), []);
    assert_eq!(changed::<RenderTag>(&world, since), []);
    assert_eq!(world.holders_changed_since(cast.note, since), []);
    let after = Upkeep::of(&world);
    assert_eq!(after.epochs, before.epochs);
    assert_eq!(after.pages, before.pages, "orders and ticks");
}

/// **A second wipe with nothing changed since the first shows no change**, though the first
/// one put rows back in their places.
#[test]
fn a_wipe_repeated_with_nothing_changed_shows_no_change() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    assert!(world.despawn(cast.entities[4]));
    wipe(&mut world, sheet);
    let before = Upkeep::of(&world);
    let since = just_ran(&mut world);

    wipe(&mut world, sheet);

    assert_eq!(changed::<Position>(&world, since), []);
    let after = Upkeep::of(&world);
    assert_eq!(after.epochs, before.epochs);
    assert_eq!(after.pages, before.pages, "orders and ticks");
}

/// No column of the row parted for it: the marks are what came back.
#[test]
fn a_marker_given_or_taken_since_shows_as_changed() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let [given, taken] = [cast.entities[0], cast.entities[1]];
    world.add_component(given, RenderTag).expect("new");
    world.remove_component::<RenderTag>(taken).expect("held");
    let epoch = world.domain_epoch(SemanticDomain::Render);
    let since = just_ran(&mut world);

    wipe(&mut world, sheet);

    assert!(world.get::<RenderTag>(given).is_none(), "given since");
    assert!(world.get::<RenderTag>(taken).is_some(), "taken since");
    assert!(changed::<RenderTag>(&world, since).contains(&taken));
    assert!(world.domain_epoch(SemanticDomain::Render) > epoch);
}

#[test]
fn a_component_added_since_is_gone_and_one_removed_is_back_as_changed() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let [gains, loses] = [cast.entities[1], cast.entities[6]];
    let speed = SoaSpeed { x: 8.0 };
    world.add_component(gains, speed).expect("new");
    world.remove_component::<Velocity>(loses).expect("held");
    let since = just_ran(&mut world);

    wipe(&mut world, sheet);

    assert!(world.get::<Velocity>(loses) == Some(&Velocity(6)));
    assert!(changed::<Velocity>(&world, since).contains(&loses));
    assert!(world.clone_component::<SoaSpeed>(gains).is_none());
    let fast = world.query::<(EntityId, &Velocity)>().count();
    assert_eq!(fast, 8, "each once, wherever it went meanwhile");
}

/// An observer that began on the sheet still watches, and none is told it never ran.
#[test]
fn observers_and_the_clock_go_on_through_a_wipe() {
    let (mut world, cast) = crowd();
    let known = Observer::DataSystem("sheets_test_known");
    let skipped = Observer::DataSystem("sheets_test_skipped");
    let sheet = world.lay_sheet();
    let ran = world.begin_run();
    world.note_observer_run(known, ran);
    world.note_observer_run(skipped, ran);
    world.end_run();
    world.note_observer_skip(skipped);
    // Watched from now on: its columns keep a tick per row.
    let watched = ComponentKey::of::<Velocity>();
    assert!(!world.is_observed(watched), "the premise");
    world.observe(watched);
    let (now, instance) = (world.current_tick(), world.instance_id());

    wipe(&mut world, sheet);

    assert!(world.current_tick() >= now, "the clock never goes back");
    assert_eq!(world.instance_id(), instance, "it is the same world");
    assert_eq!(world.observer_last_seen(known), ran);
    assert!(!world.observer_resumes(known));
    assert!(world.observer_resumes(skipped));
    assert!(world.is_observed(watched));

    let since = just_ran(&mut world);
    let written = cast.entities[3];
    world.get_mut::<Velocity>(written).expect("held").0 = 33;
    assert_eq!(changed::<Velocity>(&world, since), [written], "that row");
}

/// **What an observer had still to look at when the sheet was laid, it looks at again**: what
/// it made of it since is undone. What it had seen by then, it does not see twice.
#[test]
fn a_change_an_observer_had_not_seen_at_the_lay_is_seen_again_after_each_wipe() {
    let (mut world, cast) = crowd();
    let observer = Observer::DataSystem("follower");
    world.observe(ComponentKey::of::<Position>());
    let run = |world: &mut World| {
        let since = world.observer_last_seen(observer);
        let tick = world.begin_run();
        let seen = changed::<Position>(world, since);
        world.note_observer_run(observer, tick);
        world.end_run();
        seen
    };
    assert!(!run(&mut world).is_empty(), "the premise: a first run");
    let edited = cast.entities[3];
    world.get_mut::<Position>(edited).expect("held").0 = 7;
    let sheet = world.lay_sheet();
    assert_eq!(run(&mut world), [edited]);

    for _ in 0..2 {
        assert_eq!(run(&mut world), []);
        wipe(&mut world, sheet);
        assert_eq!(run(&mut world), [edited]);
    }
}

/// A sheet laid before anything ran: every observer starts over on what it holds.
#[test]
fn an_observer_that_first_ran_since_the_lay_sees_all_of_it_again() {
    let (mut world, _) = crowd();
    let observer = Observer::Flow("follower");
    world.observe(ComponentKey::of::<Position>());
    let sheet = world.lay_sheet();
    let all = changed::<Position>(&world, Tick(0));
    let since = just_ran(&mut world);
    world.note_observer_run(observer, since);

    wipe(&mut world, sheet);

    assert_eq!(changed::<Position>(&world, since), all);
}
