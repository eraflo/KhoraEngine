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

//! Where a zone of a game stands.

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;

/// A zone a game opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneState {
    /// The zone.
    pub zone: ZoneId,
    /// The level it was opened from.
    pub level: AssetUUID,
    /// Whether it is there.
    pub stage: ZoneStage,
}

/// Whether a zone is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoneStage {
    /// Its level is being read: nothing of it is there yet.
    Opening,
    /// Its entities are in the world.
    Open,
    /// It was left, and what was done in it is kept.
    Closed {
        /// Why what was done in it could not be written, when it was tried.
        problem: Option<String>,
    },
}
