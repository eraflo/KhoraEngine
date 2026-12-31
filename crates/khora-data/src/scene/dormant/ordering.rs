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

//! The order of children, told by those asleep and by the world they sleep in.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use crate::scene::sheet::{place, Children, Placed};
use crate::scene::{SaveRecord, SceneRecord};

/// Has one of the two tell the order of each parent's children: what `kept` hold of it while the
/// children stand as it places them, else `save`.
///
/// `now` is how they stand in the world, without those that go back beneath another; `below` the
/// level they are of.
pub(super) fn settle_orders<'k>(
    save: &mut SaveRecord,
    kept: impl IntoIterator<Item = &'k mut SaveRecord>,
    now: &Children,
    below: &SceneRecord,
) {
    let kept = kept.into_iter().flat_map(|kept| {
        let own = kept.imprints.iter_mut().map(|imprint| &mut imprint.sheet);
        own.chain([&mut kept.sheet])
    });
    let mut kept: Vec<_> = kept.map(|sheet| &mut sheet.orders).collect();
    let mut told: HashMap<Option<PersistentId>, Vec<&[Placed]>> = HashMap::new();
    for order in kept.iter().flat_map(|orders| orders.iter()) {
        told.entry(order.parent).or_default().push(&order.placed);
    }
    if told.is_empty() {
        return;
    }

    let ranks = below.entities.iter().enumerate();
    let ranks: HashMap<PersistentId, usize> = ranks.map(|(rank, id)| (*id, rank)).collect();
    let stands = |parent: &Option<PersistentId>, orders: &[&[Placed]]| {
        let now = now.get(parent).map_or(&[][..], Vec::as_slice);
        // As a load lists them before it places any.
        let mut then = now.to_vec();
        then.sort_by_key(|id| ranks.get(id).copied().unwrap_or(usize::MAX));
        orders.iter().for_each(|placed| place(&mut then, placed));
        then == now
    };
    let told = told
        .iter()
        .filter(|(parent, orders)| stands(parent, orders));
    let standing: HashSet<Option<PersistentId>> = told.map(|(parent, _)| *parent).collect();
    for orders in &mut kept {
        orders.retain(|order| standing.contains(&order.parent));
    }
    let own = &mut save.sheet.orders;
    own.retain(|order| !standing.contains(&order.parent));
}
