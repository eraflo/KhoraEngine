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

//! A photo and its world hold one copy of what neither wrote since: the same values at the
//! same addresses, and nothing cloned that nobody else reads.

use std::cell::Cell;

use super::*;
use crate::ecs::Without;

/// Returns where the column holding `entity`'s component `key` is, whatever its layout.
#[track_caller]
fn column_at(world: &World, entity: EntityId, key: ComponentKey) -> *const () {
    let (column, _) = world.cell(entity, key).expect("held");
    std::ptr::from_ref(column).cast()
}

/// Returns whether `a` and `b` hold `entity`'s component `T` at one address.
#[track_caller]
fn shares<T: Component>(a: &World, b: &World, entity: EntityId) -> bool {
    let (a, b) = (a.get::<T>(entity), b.get::<T>(entity));
    std::ptr::eq(a.expect("held"), b.expect("held"))
}

/// The entities of `a` and the components of theirs whose columns `b` does not share.
pub(in crate::ecs::tests) fn parted(
    a: &World,
    b: &World,
    cast: &Cast,
) -> Vec<(usize, &'static str)> {
    let keys = [
        ("Position", ComponentKey::of::<Position>()),
        ("Velocity", ComponentKey::of::<Velocity>()),
        ("Name", ComponentKey::of::<NonCopyableComponent>()),
        ("Speed", ComponentKey::of::<SoaSpeed>()),
        ("RenderId", ComponentKey::of::<RenderId>()),
        ("Parent", ComponentKey::of::<Parent>()),
        ("Children", ComponentKey::of::<Children>()),
        ("Note", cast.note),
    ];
    let mut parted = Vec::new();
    for (n, &entity) in cast.entities.iter().enumerate() {
        for (name, key) in keys {
            if a.cell(entity, key).is_some()
                && column_at(a, entity, key) != column_at(b, entity, key)
            {
                parted.push((n, name));
            }
        }
    }
    parted
}

/// Six entities on two pages of `Spatial`: the first three hold a `Velocity`, the others
/// do not. All six have their `RenderId` on one page.
fn two_pages() -> (World, Vec<EntityId>) {
    let (mut world, _) = empty_world();
    let mut entities: Vec<EntityId> = (0..3)
        .map(|n| world.spawn((Position(n), Velocity(n), RenderId(n))))
        .collect();
    entities.extend((3..6).map(|n| world.spawn((Position(n), RenderId(n)))));
    (world, entities)
}

/// For each entity, whether the two share its `Position`, its `Velocity` (`true` when it
/// holds none) and its `RenderId`.
fn shared(a: &World, b: &World, entities: &[EntityId]) -> Vec<[bool; 3]> {
    (entities.iter())
        .map(|&entity| {
            let quick = a.get::<Velocity>(entity).is_some();
            [
                shares::<Position>(a, b, entity),
                !quick || shares::<Velocity>(a, b, entity),
                shares::<RenderId>(a, b, entity),
            ]
        })
        .collect()
}

const ALL_SHARED: [bool; 3] = [true; 3];

#[test]
fn a_photo_holds_every_value_where_its_world_does() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    assert_eq!(parted(&world, &photo, &cast), []);
    for &entity in &cast.entities {
        assert!(shares::<Position>(&world, &photo, entity));
        assert!(shares::<RenderId>(&world, &photo, entity));
    }
}

#[test]
fn reading_a_photographed_world_parts_nothing() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    let _ = (Held::of(&world), Held::of(&photo));
    for query in [&world, &*photo] {
        assert_eq!(query.query::<(&Position, &Velocity)>().count(), 8);
    }
    world.end_run();
    assert_eq!(parted(&world, &photo, &cast), []);
}

#[test]
fn writing_one_row_parts_that_column_of_that_page_alone() {
    let (mut world, entities) = two_pages();
    let photo = world.photo();
    world.get_mut::<Position>(entities[1]).expect("held").0 = 10;

    let own_place = [false, true, true];
    assert_eq!(
        shared(&world, &photo, &entities),
        [own_place, own_place, own_place, ALL_SHARED, ALL_SHARED, ALL_SHARED]
    );
    assert_eq!(photo.get::<Position>(entities[1]), Some(&Position(1)));
}

#[test]
fn a_component_set_by_value_parts_its_column_alone() {
    let (mut world, entities) = two_pages();
    let photo = world.photo();
    assert!(world.set_component(entities[5], RenderId(50)));
    assert_eq!(
        shared(&world, &photo, &entities),
        [[true, true, false]; 6],
        "one page of `Render`"
    );
}

/// A query that writes one of its terms reads the other where it is.
#[test]
fn a_query_parts_what_it_writes_and_not_what_it_reads() {
    let (mut world, entities) = two_pages();
    let photo = world.photo();
    for (place, speed) in world.query_mut::<(&mut Position, &Velocity)>() {
        let mut place = place;
        place.0 += speed.0;
    }
    let own_place = [false, true, true];
    assert_eq!(
        shared(&world, &photo, &entities),
        [own_place, own_place, own_place, ALL_SHARED, ALL_SHARED, ALL_SHARED]
    );
}

/// An exclusion by a component of another domain is judged before what the query writes is
/// made the world's own.
#[test]
fn a_query_that_excludes_every_row_of_a_page_parts_nothing() {
    let (mut world, entities) = two_pages();
    for &entity in &entities {
        world.add_component(entity, RenderTag).expect("new");
    }
    let photo = world.photo();

    let untagged = world.query_mut::<(&mut Position, Without<RenderTag>)>();
    assert_eq!(untagged.count(), 0, "all are tagged");

    assert_eq!(shared(&world, &photo, &entities), [ALL_SHARED; 6]);
}

#[test]
fn a_script_field_written_parts_its_component_alone() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    let count = ScriptValue::Int(9);
    write(&mut world, cast.entities[0], cast.note, "count", count).expect("a count");
    let parted = parted(&world, &photo, &cast);
    assert!(parted.contains(&(0, "Note")), "{parted:?}");
    assert!(
        parted.iter().all(|(_, component)| *component == "Note"),
        "{parted:?}"
    );
}

/// A marker is a mark on its row: no column of the row moves.
#[test]
fn a_marker_given_or_taken_parts_no_column() {
    let (mut world, cast) = crowd();
    let photo = world.photo();
    world
        .add_component(cast.entities[0], RenderTag)
        .expect("new");
    world
        .remove_component::<RenderTag>(cast.entities[1])
        .expect("held");
    assert_eq!(parted(&world, &photo, &cast), []);
    assert!(photo.get::<RenderTag>(cast.entities[0]).is_none());
    assert!(photo.get::<RenderTag>(cast.entities[1]).is_some());
}

#[test]
fn a_row_gone_from_one_page_leaves_the_other_pages_shared() {
    let (mut world, entities) = two_pages();
    let nowhere_else = world.spawn(Position(6));
    let photo = world.photo();
    assert!(world.despawn(nowhere_else));
    assert_eq!(
        shared(&world, &photo, &entities[..3]),
        [ALL_SHARED; 3],
        "the page that lost no row"
    );
    world.spawn((Position(7), Velocity(7)));
    assert!(shares::<RenderId>(&world, &photo, entities[0]));
}

#[test]
fn two_photos_in_a_row_share_everything() {
    let (mut world, cast) = crowd();
    let first = world.photo();
    let second = world.photo();
    assert_eq!(parted(&first, &second, &cast), []);
    assert_eq!(parted(&world, &second, &cast), []);
}

/// The world's next photo shares what the world has become, its own copy included; the
/// first shares what did not move with both.
#[test]
fn a_photo_shares_what_its_world_parted_from_the_one_before() {
    let (mut world, entities) = two_pages();
    let first = world.photo();
    world.get_mut::<Position>(entities[0]).expect("held").0 = 10;
    let second = world.photo();

    assert_eq!(shared(&world, &second, &entities), [ALL_SHARED; 6]);
    assert!(!shares::<Position>(&first, &second, entities[0]));
    assert!(shares::<Velocity>(&first, &second, entities[0]));
    assert!(shares::<Position>(&first, &second, entities[4]));

    // Written again, it leaves both photos as they are.
    world.get_mut::<Position>(entities[0]).expect("held").0 = 20;
    let places = [&*first, &*second, &world].map(|held| held.get::<Position>(entities[0]));
    assert_eq!(
        places,
        [&Position(0), &Position(10), &Position(20)].map(Some)
    );
}

// --- what a write clones ---

thread_local! {
    /// How many [`Counted`] this test cloned.
    static CLONES: Cell<usize> = const { Cell::new(0) };
}

/// A component that counts its clones.
#[derive(Debug, PartialEq)]
pub(in crate::ecs::tests) struct Counted(pub(in crate::ecs::tests) i32);
impl Clone for Counted {
    fn clone(&self) -> Self {
        CLONES.with(|clones| clones.set(clones.get() + 1));
        Self(self.0)
    }
}
impl Component for Counted {}

/// How many [`Counted`] `change` clones.
pub(in crate::ecs::tests) fn clones_of(change: impl FnOnce()) -> usize {
    let before = CLONES.with(Cell::get);
    change();
    CLONES.with(Cell::get) - before
}

/// Ten [`Counted`] on one page.
pub(in crate::ecs::tests) fn counted() -> (World, Vec<EntityId>) {
    let (mut world, _) = empty_world();
    world.register_component::<Counted>(SemanticDomain::Spatial);
    let entities = (0..10).map(|n| world.spawn((Counted(n), Position(n))));
    let entities = entities.collect();
    (world, entities)
}

pub(in crate::ecs::tests) fn add_one(world: &mut World, entity: EntityId) {
    world.get_mut::<Counted>(entity).expect("held").0 += 1;
}

/// One write copies the column it writes, once: the photo itself copies nothing.
#[test]
fn a_column_is_cloned_by_its_first_write_alone() {
    let (mut world, entities) = counted();
    let mut photo = None;
    assert_eq!(clones_of(|| photo = Some(world.photo())), 0, "the photo");
    assert_eq!(clones_of(|| add_one(&mut world, entities[3])), 10);
    let again = clones_of(|| {
        for &entity in &entities {
            add_one(&mut world, entity);
        }
        for mut one in world.query_mut::<&mut Counted>() {
            one.0 += 1;
        }
        world.spawn((Counted(10), Position(10)));
        assert!(world.despawn(entities[0]));
    });
    assert_eq!(again, 0, "the column is the world's own");
    let photo = photo.expect("taken");
    assert_eq!(photo.get::<Counted>(entities[3]), Some(&Counted(3)));
}

/// Every way to write, move or remove a row, of a world whose photo is gone.
#[test]
fn a_world_written_after_its_photo_is_gone_copies_nothing() {
    type Change = fn(&mut World, &[EntityId]);
    let changes: [(&str, Change); 8] = [
        ("a write", |world, entities| add_one(world, entities[3])),
        ("a write by value", |world, entities| {
            assert!(world.set_component(entities[3], Counted(33)));
        }),
        ("a query", |world, _| {
            for mut one in world.query_mut::<&mut Counted>() {
                one.0 += 1;
            }
        }),
        ("several at once", |world, entities| {
            for one in world.get_many_mut::<Counted, 2>([entities[1], entities[2]]) {
                one.expect("held").0 += 1;
            }
        }),
        ("a spawn", |world, _| {
            world.spawn((Counted(10), Position(10)));
        }),
        ("a despawn", |world, entities| {
            assert!(world.despawn(entities[3]));
        }),
        ("a domain left", |world, entities| {
            let left = world.remove_component_domain::<Counted>(entities[3]);
            assert!(left.is_some());
            compact(world);
        }),
        ("a component of another domain", |world, entities| {
            world.add_component(entities[3], RenderId(3)).expect("new");
        }),
    ];
    for (what, change) in changes {
        let (mut world, entities) = counted();
        drop(world.photo());
        assert_eq!(clones_of(|| change(&mut world, &entities)), 0, "{what}");
    }

    // A row that migrates is copied as ever, and it alone.
    let (mut world, entities) = counted();
    drop(world.photo());
    let moved = clones_of(|| {
        world.add_component(entities[3], Velocity(3)).expect("new");
        compact(&mut world);
    });
    assert_eq!(moved, 1, "a migration");
}

/// While another photo holds the column, it is not the world's to take back.
#[test]
fn a_column_another_photo_holds_is_cloned_still() {
    let (mut world, entities) = counted();
    let kept = world.photo();
    drop(world.photo());
    assert_eq!(clones_of(|| add_one(&mut world, entities[3])), 10);
    assert_eq!(kept.get::<Counted>(entities[3]), Some(&Counted(3)));
    assert_eq!(world.get::<Counted>(entities[3]), Some(&Counted(4)));
}
