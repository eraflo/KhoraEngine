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

//! Merges of real worlds edited two ways, read back as worlds.

mod entities;
mod fixtures;
mod hierarchy;
mod imprints;
mod laws;
mod lists;
mod reading;
mod values;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::merge::{Best, Counter, Gauge};

use super::{merge_scenes, MergeConflict, MergeConflictKind, SceneMerge};
use crate::ecs::{Component, Light, Name, Parent, Transform, World};
use crate::scene::sheet::tests::{
    assert_same_world, at, edited, id, level, opened, order_under, place,
};
use crate::scene::{CompactEncoding, SceneEncoding, SceneRecord};
use fixtures::{MergeCreature, MergeForm, MergeLife, MergePurse, MergeSpan};

/// An edit of a world, as an author makes one.
type Edit = Box<dyn Fn(&mut World)>;

/// The merge of `ours` and `theirs`, two edits of `base`.
#[track_caller]
fn merged(base: &SceneRecord, ours: &SceneRecord, theirs: &SceneRecord) -> SceneMerge {
    match merge_scenes(base, ours, theirs) {
        Ok(merge) => merge,
        Err(failure) => panic!("the merge is refused: {failure}"),
    }
}

/// A conflict on entity `n`, named `name`; `component` and `path` empty for the whole of either.
fn conflict(
    n: u64,
    name: &str,
    component: &str,
    path: &str,
    kind: MergeConflictKind,
) -> MergeConflict {
    let said = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    MergeConflict {
        entity: id(n),
        name: said(name),
        component: said(component),
        path: path.to_owned(),
        kind,
    }
}

/// The bytes of a scene file's payload holding `record`.
fn bytes(record: &SceneRecord) -> Vec<u8> {
    CompactEncoding.encode(record).expect("the record encodes")
}

/// An edit of the component `T` entity `n` holds.
fn change<T: Component>(n: u64, edit: impl Fn(&mut T) + 'static) -> Edit {
    Box::new(move |world| {
        let entity = at(world, n);
        change_on(world, entity, &edit);
    })
}

/// Changes the component `T` of `entity` with `edit`.
#[track_caller]
fn change_on<T: Component>(world: &mut World, entity: EntityId, edit: impl Fn(&mut T)) {
    let mut value = world.clone_component::<T>(entity).expect("it holds one");
    edit(&mut value);
    assert!(world.set_component(entity, value));
}

/// An edit that names entity `n` `name`.
fn rename(n: u64, name: &'static str) -> Edit {
    change(n, move |held: &mut Name| *held = Name::new(name))
}

/// An edit that gives entity `n`, which holds none, the component `value`.
fn give<T: Component>(n: u64, value: T) -> Edit {
    Box::new(move |world| {
        let entity = at(world, n);
        world
            .add_component(entity, value.clone())
            .expect("it had none");
    })
}

/// An edit that takes the component `T` off entity `n`.
fn take_off<T: Component>(n: u64) -> Edit {
    Box::new(move |world| {
        let entity = at(world, n);
        world.remove_component::<T>(entity).expect("it held one");
    })
}

/// An edit that hangs entity `n` from `parent`, a root for `None`.
fn hang(n: u64, parent: Option<u64>) -> Edit {
    Box::new(move |world| {
        let parent = parent.map(|parent| at(world, parent));
        let entity = at(world, n);
        assert!(world.set_parent(entity, parent), "a loop of its own");
    })
}

/// An edit that erases entity `n` and what hangs from it.
fn erase(n: u64) -> Edit {
    Box::new(move |world| {
        let entity = at(world, n);
        assert!(world.despawn_subtree(entity) > 0);
    })
}

/// An edit that makes entity `n`, named `name`, under `parent`.
fn make(n: u64, name: &'static str, parent: Option<u64>) -> Edit {
    Box::new(move |world| {
        let parent = parent.map(|parent| at(world, parent));
        let entity = place(world, n, Name::new(name));
        assert!(world.set_parent(entity, parent));
    })
}

/// One edit made of `edits`, in turn.
fn all(edits: Vec<Edit>) -> Edit {
    Box::new(move |world| edits.iter().for_each(|edit| edit(world)))
}

/// `record` once each of `edits` changed it, in turn.
fn after(record: &SceneRecord, edits: &[&Edit]) -> SceneRecord {
    edited(record, |world| edits.iter().for_each(|edit| edit(world)))
}

/// Asserts two edits of `base` that do not meet are both in their merge, whoever merges.
#[track_caller]
fn assert_both_kept(base: &SceneRecord, one: &Edit, other: &Edit) {
    let [ours, theirs] = [one, other].map(|edit| after(base, &[edit]));
    let both = after(base, &[one, other]);
    let [here, there] = [merged(base, &ours, &theirs), merged(base, &theirs, &ours)];
    for merge in [&here, &there] {
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &both);
    }
    assert!(
        bytes(&here.record) == bytes(&there.record),
        "two files, by who merges"
    );
}

/// The component `T` of entity `n` once `record` is loaded, `None` when it holds none.
fn held<T: Component>(record: &SceneRecord, n: u64) -> Option<T> {
    let world = opened(record);
    world.clone_component::<T>(at(&world, n))
}

/// What entity `n` hangs from once `record` is loaded, by the number the tests give it.
fn parent_of(record: &SceneRecord, n: u64) -> Option<u64> {
    let world = opened(record);
    let parent = world.get::<Parent>(at(&world, n))?.0;
    world.persistent_id(parent).map(PersistentId::to_bits)
}

/// The kind a conflict has once the two sides are swapped.
fn mirrored(kind: MergeConflictKind) -> MergeConflictKind {
    use MergeConflictKind::*;
    match kind {
        ErasedByOurs => ErasedByTheirs,
        ErasedByTheirs => ErasedByOurs,
        TakenOffByOurs => TakenOffByTheirs,
        TakenOffByTheirs => TakenOffByOurs,
        BothChanged | Refused | Loop | Unfit => kind,
    }
}
