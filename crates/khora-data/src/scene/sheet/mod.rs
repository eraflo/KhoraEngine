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

//! A sheet: how a world differs from the level below it, as records.

mod child_order;
mod compose;
mod difference;
mod hierarchy;
mod leaf_path;
mod leaves;
mod merging;
mod tolerance;
mod trait_column;

pub use super::record::Digest;
pub use child_order::{ChildOrder, Placed};
pub use leaf_path::{LeafPath, LeafStep};
pub use trait_column::TraitColumn;

use khora_core::ecs::PersistentId;

use super::save::RemovedComponents;
use super::scene_record::SceneRecord;

/// How a world differs from the level it was laid over, by value, entity and place.
///
/// Taken by [`between`](Self::between), laid over a level that may have moved
/// since by [`over`](Self::over). Holds no world: a sheet is records.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    /// The values that differ from the level's, one column per component and leaf.
    pub traits: Vec<TraitColumn>,
    /// The entities the sheet makes, with every component they have.
    pub drawn: SceneRecord,
    /// The components the sheet puts on entities of the level, whole.
    pub added: SceneRecord,
    /// The components taken off entities of the level, by name.
    pub removed: Vec<RemovedComponents>,
    /// The entities of the level that are gone.
    pub erased: Vec<PersistentId>,
    /// The children placed otherwise than in the level, by parent.
    pub orders: Vec<ChildOrder>,
    /// The checked components [`traits`](Self::traits) touches, whole, for a merge the check refuses.
    pub witnesses: SceneRecord,
}

impl Sheet {
    /// Returns whether the sheet holds no difference.
    pub fn is_empty(&self) -> bool {
        // Not `witnesses`: they only back up a value of `traits`.
        self.traits.is_empty()
            && self.drawn.entities.is_empty()
            && self.added.entities.is_empty()
            && self.removed.is_empty()
            && self.erased.is_empty()
            && self.orders.is_empty()
    }
}

#[cfg(test)]
mod tests;
