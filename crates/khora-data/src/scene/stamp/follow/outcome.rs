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

//! What a follow came to.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;

use super::super::super::record::LoadReport;

/// What a follow came to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FollowOutcome {
    /// The stamps the imprints follow now, whether anything in them changed or not.
    pub followed: Vec<AssetUUID>,
    /// The stamps set aside, each with its reason: their imprints stay as they were.
    pub refused: Vec<(AssetUUID, String)>,
    /// What the merges adapted, on the live entities.
    pub report: LoadReport,
    /// The root of the imprint each entry of `report` is about, in its order.
    pub about: Vec<EntityId>,
}
