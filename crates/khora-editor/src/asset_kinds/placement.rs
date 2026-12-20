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

//! [`Placement`], where an asset dropped into the scene lands.

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::prelude::ecs::EntityId;

/// Where an asset dropped into the scene lands.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placement {
    /// The asset's identity.
    pub asset: AssetUUID,
    /// The drop point, in world space.
    pub point: [f32; 3],
    /// The entity to parent what is made under, `None` for the scene's root.
    pub parent: Option<EntityId>,
}
