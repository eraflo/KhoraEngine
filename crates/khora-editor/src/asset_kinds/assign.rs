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

//! [`Assign`], what a drop on an entity gives it.

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::prelude::ecs::EntityId;
use khora_sdk::GameWorld;

/// A kind's own way to give an asset to an entity.
pub(crate) type AssignFn = fn(&mut GameWorld, EntityId, AssetUUID);

/// What a drop on an entity (the row, else the selection) gives it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Assign {
    /// The kind's reference component, naming the asset.
    Attach,
    /// What the kind's own function gives.
    Custom(AssignFn),
}
