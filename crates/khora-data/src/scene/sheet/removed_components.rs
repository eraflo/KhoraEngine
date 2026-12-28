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

//! [`RemovedComponents`], what a sheet takes off one entity.

use khora_core::ecs::PersistentId;
use serde::{Deserialize, Serialize};

/// The components taken off one of a level's entities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemovedComponents {
    /// The level's entity.
    pub entity: PersistentId,
    /// The components taken off it, by name.
    pub components: Vec<String>,
}
