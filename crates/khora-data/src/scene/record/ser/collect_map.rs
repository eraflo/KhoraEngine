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

//! [`CollectMap`], the entries of a map.

use serde::ser::{self, Serialize};

use super::writer::Writer;
use crate::scene::record::{Record, RecordError};

/// Collects the entries of a map.
pub(super) struct CollectMap<'a, 'r> {
    pub(super) writer: &'a mut Writer<'r>,
    pub(super) entries: Vec<(Record, Record)>,
    pub(super) key: Option<Record>,
}

impl ser::SerializeMap for CollectMap<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), RecordError> {
        self.key = Some(self.writer.nested(key)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecordError> {
        let key = self
            .key
            .take()
            .ok_or_else(|| RecordError("a map value was written before its key".to_owned()))?;
        let value = self.writer.nested(value)?;
        self.entries.push((key, value));
        Ok(())
    }
    fn end(self) -> Result<Record, RecordError> {
        Ok(Record::Map(self.entries))
    }
}
