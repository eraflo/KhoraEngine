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

//! [`PendingComponent`], a component value read from a save, waiting to be added.

use khora_core::ecs::entity::EntityId;

use crate::ecs::{AnyVec, World};

/// A component value waiting to be added to an entity.
pub trait PendingComponent: Send {
    /// Appends the value as a new row of its page column, so no entity migrates.
    fn push_into(self: Box<Self>, column: &mut dyn AnyVec);

    /// Adds the component to `entity` on its own, outside a page being built.
    ///
    /// # Errors
    ///
    /// When the world cannot add the component to `entity`, with the world's reason.
    fn commit(self: Box<Self>, world: &mut World, entity: EntityId) -> Result<(), String>;

    /// Writes the component over the one `entity` holds, or adds it.
    ///
    /// # Errors
    ///
    /// As [`commit`](Self::commit).
    fn replace(self: Box<Self>, world: &mut World, entity: EntityId) -> Result<(), String>;
}
