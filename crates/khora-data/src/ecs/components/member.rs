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
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_macros::Component;

/// Ties an entity to the imprint it is part of, and to its place in the stamp.
///
/// Written when an imprint is laid, left out of the link a scene saves. An
/// outermost imprint's root holds none; a nested one's holds the outer imprint's.
/// See the book: concepts/stamps.md, "A link, not a copy".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
#[component(domain = Spatial, provenance = ToolAuthored)]
pub struct Member {
    /// The root of the innermost imprint this entity is part of.
    pub root: EntityId,
    /// The entity's own id in that imprint's stamp.
    pub slot: PersistentId,
}

impl Default for Member {
    fn default() -> Self {
        Self {
            root: EntityId {
                index: 0,
                generation: 0,
            },
            slot: PersistentId::from_bits(0),
        }
    }
}
