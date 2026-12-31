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

//! What stands for an entity of a saved game whose stamp is missing.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_macros::Component;

/// An entity of a saved game loaded without what it needs, a stamp of a mod taken off.
///
/// It has its parent, and nothing else. What it was is kept here as bytes, goes into the next
/// saves, and is back once a load finds what was missing. Destroyed, it does not come back.
/// See the book: concepts/saves.md, "When a mod is gone".
#[derive(Debug, Clone, PartialEq, Eq, Default, Component)]
#[component(domain = Spatial, provenance = Runtime, resumable)]
pub struct Dormant {
    /// The stamps the game goes without that it needs.
    pub needs: Vec<AssetUUID>,
    /// Whom what is kept names.
    pub names: Vec<EntityId>,
    /// The zone it fell asleep in; `None` for the game's own part.
    pub(crate) place: Option<ZoneId>,
    /// What the save said of it.
    pub(crate) kept: Vec<u8>,
}
