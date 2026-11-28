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

mod collect;
mod collect_map;
mod collect_struct;
mod writer;

use khora_core::ecs::entity::EntityId;
use serde::ser::Serialize;

use super::{EntityRef, Record, RecordError};
use writer::Writer;

/// Turns the entities a value refers to into references a save can keep, and
/// hears of what a save cannot keep.
pub trait ReferenceWriter {
    /// Returns the reference that stands for `entity` in the save being written.
    fn write_entity(&mut self, entity: EntityId) -> EntityRef;

    /// Notes that the value being written holds what only this session holds
    /// (a reference to a value made in code), at any depth.
    ///
    /// The record is written whole all the same. A save to a file leaves such
    /// a value out and says so; a copy within the session keeps it, and
    /// ignores this, as the default does.
    fn write_session_only(&mut self) {}
}

/// Writes `value` as a record.
///
/// # Errors
///
/// When `value` nests deeper than `MAX_DEPTH`, or its serialization fails or
/// writes a shape a record cannot hold.
pub fn to_record<T: Serialize + ?Sized>(
    value: &T,
    references: &mut dyn ReferenceWriter,
) -> Result<Record, RecordError> {
    let mut writer = Writer {
        references,
        depth: 0,
        own_record: false,
    };
    value.serialize(&mut writer)
}
