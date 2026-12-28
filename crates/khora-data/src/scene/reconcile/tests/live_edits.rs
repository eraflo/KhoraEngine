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

//! What the world changed since it was laid, and what the new record changed too.

use std::cell::RefCell;

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_core::renderer::api::gpu_scene::Mesh;

use super::*;
use crate::ecs::{AssetRef, BodyMotion, Children, Light, Name, Parent, Transform};
use crate::scene::sheet::tests::laws::{
    for_each_case, random_edit, random_level, AUTHORS, PLAYERS,
};
use crate::scene::sheet::tests::{at, edited, entry, id, level, place};
use crate::scene::Sheet;

/// A parent 1 and its child 2, each placed and named.
fn pair() -> SceneRecord {
    level(|world| {
        let parent = place(world, 1, (Transform::identity(), Name::new("parent")));
        let child = place(world, 2, (Transform::identity(), Name::new("child")));
        assert!(world.set_parent(child, Some(parent)));
    })
}

/// Renames entity `n` of `world`.
fn rename(world: &mut World, n: u64, name: &str) {
    let entity = at(world, n);
    world.get_mut::<Name>(entity).expect("named").0 = name.to_owned();
}

/// The name of entity `n` of `world`.
fn name(world: &World, n: u64) -> String {
    let held = world.get::<Name>(at(world, n)).expect("named");
    held.as_str().to_owned()
}

/// Spawns entity `n`, named, under the entity `parent` of `world`.
fn hang(world: &mut World, n: u64, parent: u64) -> EntityId {
    let parent = at(world, parent);
    let entity = place(world, n, Name::new("hung"));
    assert!(world.set_parent(entity, Some(parent)));
    entity
}

/// Brings `world`, laid from `from`, to `to`, and asserts it becomes what a sheet
/// of its edits laid over `to` loads as, with what that sheet reports.
#[track_caller]
fn bring_as_a_sheet_does(
    world: &mut World,
    from: &SceneRecord,
    to: &SceneRecord,
) -> HashSet<ReportEntry> {
    let (expected, said) = Sheet::between(from, &captured(world)).over(to);
    let before = entities(world);

    let report = bring(world, from, to);

    assert_is_a_load_of(world, &expected);
    assert_survivors_keep_their_entity(&before, &entities(world));
    let disagreed = disagreements(&report.entries);
    assert_eq!(disagreed, said.iter().cloned().collect());
    disagreed
}

/// Any edits of the world, against any change of the record.
#[test]
fn what_the_world_changed_stays() {
    let met = RefCell::new(HashSet::new());
    for_each_case(|rng| {
        let from = random_level(rng, true);
        let now = random_edit(rng, &from, PLAYERS, true);
        let to = random_edit(rng, &from, AUTHORS, true);
        let mut world = opened(&now);
        let disagreed = bring_as_a_sheet_does(&mut world, &from, &to);
        met.borrow_mut()
            .extend(disagreed.into_iter().map(|entry| entry.kind));
    });

    // The law says nothing of a disagreement no case holds.
    let every = [
        ReportKind::BothChanged,
        ReportKind::RemovedFromScene,
        ReportKind::MergeRefused,
    ];
    assert_eq!(met.into_inner(), HashSet::from(every));
}

/// One value moved on each side of a component, and one moved on both.
#[test]
fn a_value_moved_on_both_sides_stays_the_worlds_and_is_reported() {
    let from = pair();
    let mut world = opened(&from);
    let child = at(&world, 2);
    rename(&mut world, 2, "the world's");
    let place = Vec3::new(5.0, 0.0, 0.0);
    world
        .get_mut::<Transform>(child)
        .expect("placed")
        .translation = place;
    let size = Vec3::new(2.0, 2.0, 2.0);
    let to = edited(&from, |world| {
        rename(world, 2, "the record's");
        let child = at(world, 2);
        world.get_mut::<Transform>(child).expect("placed").scale = size;
    });

    let disagreed = bring_as_a_sheet_does(&mut world, &from, &to);

    assert_eq!(name(&world, 2), "the world's");
    let held = world.get::<Transform>(child).expect("placed");
    assert_eq!((held.translation, held.scale), (place, size));
    let both = entry(2, "Name", "", ReportKind::BothChanged);
    assert_eq!(disagreed, HashSet::from([both]));
}

/// The new record lost the entity it hung from: it is the world's own, and stays.
#[test]
fn an_entity_the_world_made_under_a_lost_one_becomes_a_root() {
    let from = pair();
    let mut world = opened(&from);
    let lost = at(&world, 2);
    let made = hang(&mut world, 30, 2);
    let under = hang(&mut world, 31, 30);
    let to = edited(&from, |world| {
        let lost = at(world, 2);
        assert_eq!(world.despawn_subtree(lost), 1);
    });

    bring_as_a_sheet_does(&mut world, &from, &to);

    assert!(!world.contains(lost));
    assert!(world.contains(made) && world.contains(under));
    assert!(world.get::<Parent>(made).is_none(), "nothing holds it");
    assert_eq!(world.get::<Parent>(under), Some(&Parent(made)));
}

/// What the new record changes of it, and hangs under it, does not bring it back.
#[test]
fn an_entity_the_world_destroyed_stays_destroyed() {
    let from = pair();
    let mut world = opened(&from);
    let child = at(&world, 2);
    assert_eq!(world.despawn_subtree(child), 1);
    let to = edited(&from, |world| {
        rename(world, 2, "renamed");
        rename(world, 1, "renamed too");
        hang(world, 20, 2);
    });

    bring_as_a_sheet_does(&mut world, &from, &to);

    assert_eq!(world.entity_with_id(id(2)), None);
    assert_eq!(world.entity_with_id(id(20)), None);
    assert_eq!(name(&world, 1), "renamed too");
    assert_eq!(world.entity_count(), 1);
}

#[test]
fn a_component_the_world_took_off_or_put_on_stays_so() {
    let from = pair();
    let mut world = opened(&from);
    let (parent, child) = (at(&world, 1), at(&world, 2));
    world.remove_component::<Name>(child).expect("named");
    world.add_component(parent, Light::point()).expect("unlit");
    let to = edited(&from, |world| {
        rename(world, 2, "renamed");
        rename(world, 1, "renamed too");
    });

    bring_as_a_sheet_does(&mut world, &from, &to);

    assert!(world.get::<Name>(child).is_none());
    assert!(world.get::<Light>(parent).is_some());
    assert_eq!(name(&world, 1), "renamed too");
}

/// The world hung the child elsewhere, among siblings of its own.
#[test]
fn an_entity_the_world_moved_stays_where_it_hangs() {
    let from = pair();
    let mut world = opened(&from);
    let shelf = place(&mut world, 30, Name::new("shelf"));
    let first = hang(&mut world, 31, 30);
    let child = at(&world, 2);
    assert!(world.set_parent(child, Some(shelf)));
    let to = edited(&from, |world| {
        rename(world, 2, "renamed");
        hang(world, 20, 2);
    });

    bring_as_a_sheet_does(&mut world, &from, &to);

    assert_eq!(name(&world, 2), "renamed");
    let held = &world.get::<Children>(shelf).expect("two").0;
    assert_eq!(*held, [first, child]);
    assert_eq!(world.get::<Parent>(at(&world, 20)), Some(&Parent(child)));
}

/// No record holds what the engine keeps while running, nor a mesh made in
/// code: neither is taken for something the world lost.
#[test]
fn what_no_record_holds_is_left_as_it_is() {
    let (former, new) = (AssetUUID::new(), AssetUUID::new());
    let from = edited(&pair(), |world| {
        let child = at(world, 2);
        let mesh = AssetRef::<Mesh>::Asset(former);
        world.add_component(child, mesh).expect("it had none");
    });
    let mut world = opened(&from);
    let (parent, child) = (at(&world, 1), at(&world, 2));
    let motion = BodyMotion {
        linear: Vec3::X,
        ..BodyMotion::default()
    };
    world.add_component(child, motion).expect("it had none");
    let on_parent = AssetRef::<Mesh>::Made(AssetUUID::new());
    let on_child = AssetRef::<Mesh>::Made(AssetUUID::new());
    world
        .add_component(parent, on_parent.clone())
        .expect("it had none");
    assert!(world.set_component(child, on_child.clone()));
    let to = edited(&from, |world| {
        rename(world, 1, "renamed");
        rename(world, 2, "renamed too");
        let child = at(world, 2);
        assert!(world.set_component(child, AssetRef::<Mesh>::Asset(new)));
    });

    bring(&mut world, &from, &to);

    assert_eq!(world.get::<BodyMotion>(child), Some(&motion));
    assert_eq!(world.get::<AssetRef<Mesh>>(parent), Some(&on_parent));
    assert_eq!(world.get::<AssetRef<Mesh>>(child), Some(&on_child));
    assert_eq!(name(&world, 1), "renamed");
    assert_eq!(name(&world, 2), "renamed too");
}
