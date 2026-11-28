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

//! [`Recall`], the references of a value read and then written again.

use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;

use super::{EntityRef, RecordError, ReferenceReader, ReferenceWriter};

/// Resolves references through the caller's reader, and remembers which
/// reference each entity came from so writing the value again says the same.
pub(super) struct Recall<'r> {
    inner: &'r mut dyn ReferenceReader,
    seen: HashMap<EntityId, EntityRef>,
}

impl<'r> Recall<'r> {
    /// Returns a recall resolving through `inner`, having seen no entity yet.
    pub(super) fn new(inner: &'r mut dyn ReferenceReader) -> Self {
        Self {
            inner,
            seen: HashMap::new(),
        }
    }
}

impl ReferenceReader for Recall<'_> {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        let entity = self.inner.read_entity(reference)?;
        self.seen.insert(entity, reference);
        Ok(entity)
    }

    fn read_session_only(&mut self) {
        self.inner.read_session_only();
    }
}

/// Writing the value read again meets what it holds: a value only a session
/// holds is the caller's to hear about, as read.
impl ReferenceWriter for Recall<'_> {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        self.seen
            .get(&entity)
            .copied()
            .unwrap_or(EntityRef::Outside)
    }

    fn write_session_only(&mut self) {
        self.inner.read_session_only();
    }
}

#[cfg(test)]
mod tests {
    use khora_core::ecs::PersistentId;

    use super::*;

    /// A reader that binds every reference to one entity and counts the
    /// values it heard only a session holds.
    struct Counting {
        entity: EntityId,
        session_only: usize,
    }

    impl ReferenceReader for Counting {
        fn read_entity(&mut self, _: EntityRef) -> Result<EntityId, RecordError> {
            Ok(self.entity)
        }

        fn read_session_only(&mut self) {
            self.session_only += 1;
        }
    }

    /// An entity read is written back as the reference it was read from, and
    /// a value only a session holds, met reading or writing, reaches the reader.
    #[test]
    fn a_recall_writes_back_what_it_read_and_passes_on_the_session_only() {
        let mut reader = Counting {
            entity: EntityId {
                index: 4,
                generation: 1,
            },
            session_only: 0,
        };
        let reference = EntityRef::Id(PersistentId::from_bits(9));
        let mut recall = Recall::new(&mut reader);

        let entity = recall.read_entity(reference).expect("bound");
        assert_eq!(recall.write_entity(entity), reference);
        recall.read_session_only();
        recall.write_session_only();

        assert_eq!(reader.session_only, 2);
    }
}
