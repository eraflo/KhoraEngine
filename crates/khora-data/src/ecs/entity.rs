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

use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::pages::zone_table::ZoneNumber;

/// Whose a live entity is, and where its components live: one page row per semantic domain.
#[derive(Debug, Clone, Copy, Default)]
pub struct EntityMetadata {
    /// The entity's row in each domain it has components in.
    pub(crate) locations: DomainLocations,
    /// The zone it is of, or the game: the truth its pages follow.
    pub(crate) zone: ZoneNumber,
}
