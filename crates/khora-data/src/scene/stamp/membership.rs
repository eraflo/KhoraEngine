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

//! Which entities of a running world an imprint holds, by the components tying them to it.

use std::collections::HashSet;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;

use super::ImprintOf;
use crate::ecs::{Imprint, Member, World};

/// Returns the innermost imprint whose members include `entity`, if any.
///
/// Its root is `entity` itself, or what its [`Member`] names: a member moved
/// away from its imprint is still its member.
pub fn imprint_of(world: &World, entity: EntityId) -> Option<ImprintOf> {
    let of = |root: EntityId| {
        let link = world.get::<Imprint>(root)?;
        Some(ImprintOf {
            root,
            stamp: link.stamp,
        })
    };
    of(entity).or_else(|| of(world.get::<Member>(entity)?.root))
}

/// Makes the imprint rooted at `root` plain entities, their values as they are.
///
/// An imprint nested in it becomes one of its own. Returns whether it did: `false`, nothing
/// done, when `root` is no outermost imprint's root.
pub fn detach_imprint(world: &mut World, root: EntityId) -> bool {
    if world.get::<Imprint>(root).is_none() || is_nested(world, root) {
        return false;
    }
    let members: Vec<EntityId> = world
        .query::<(EntityId, &Member)>()
        .filter(|(_, member)| member.root == root)
        .map(|(entity, _)| entity)
        .collect();
    for member in members {
        world.remove_component::<Member>(member).ok();
    }
    // A member left from an imprint that is gone: it ties the root to nothing.
    world.remove_component::<Member>(root).ok();
    world.remove_component::<Imprint>(root).ok();
    true
}

/// Returns the root of every imprint of `world` with its stamp, those nested in another included.
pub(super) fn imprints(world: &World) -> impl Iterator<Item = (EntityId, AssetUUID)> + '_ {
    let imprints = world.query::<(EntityId, &Imprint)>();
    imprints.map(|(root, link)| (root, link.stamp))
}

/// Returns the imprints of a stamp that `is_known`, those part of another such one left out.
pub(super) fn outermost<'w>(
    world: &'w World,
    is_known: impl Fn(AssetUUID) -> bool + 'w,
) -> impl Iterator<Item = (EntityId, AssetUUID)> + 'w {
    imprints(world).filter(move |(root, stamp)| {
        let mut within = HashSet::from([*root]);
        let mut around = holder(world, *root);
        while let Some((root, stamp)) = around.filter(|(root, _)| within.insert(*root)) {
            if is_known(stamp) {
                return false;
            }
            around = holder(world, root);
        }
        is_known(*stamp)
    })
}

/// Returns whether the imprint rooted at `root` is part of another's.
///
/// One whose outer imprint is gone, or detached, is its own.
pub(super) fn is_nested(world: &World, root: EntityId) -> bool {
    holder(world, root).is_some()
}

/// Returns the imprint the one rooted at `root` is part of, with its stamp.
fn holder(world: &World, root: EntityId) -> Option<(EntityId, AssetUUID)> {
    let around = world.get::<Member>(root)?.root;
    Some((around, world.get::<Imprint>(around)?.stamp))
}
