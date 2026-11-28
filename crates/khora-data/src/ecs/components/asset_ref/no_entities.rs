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

//! [`NoEntities`], the references of a local source, which holds no entity.

use khora_core::ecs::entity::EntityId;

use crate::scene::record::{EntityRef, RecordError, ReferenceReader, ReferenceWriter};

/// The references of a reference's local source as a field writes and reads
/// it: a local source holds no entity.
pub(super) struct NoEntities;

impl ReferenceWriter for NoEntities {
    fn write_entity(&mut self, _: EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

impl ReferenceReader for NoEntities {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        Err(RecordError(format!(
            "a local source holds no entity: {reference:?}"
        )))
    }
}
