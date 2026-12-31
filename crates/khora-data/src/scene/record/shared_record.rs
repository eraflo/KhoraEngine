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

//! A component's value, shared by every copy of the record that holds it.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Record;

/// The value of one component in a record's page, shared by its copies until one is written.
///
/// A level is copied several times as it is read, expanded and composed, and nearly all its
/// values go through as they are: a copy costs a count, and writing through [`DerefMut`]
/// parts the value first.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedRecord(Arc<Record>);

impl SharedRecord {
    /// Returns the value itself, copied only when another record shares it.
    pub fn into_record(self) -> Record {
        Arc::unwrap_or_clone(self.0)
    }
}

impl Deref for SharedRecord {
    type Target = Record;

    fn deref(&self) -> &Record {
        &self.0
    }
}

impl DerefMut for SharedRecord {
    fn deref_mut(&mut self) -> &mut Record {
        Arc::make_mut(&mut self.0)
    }
}

impl From<Record> for SharedRecord {
    fn from(value: Record) -> Self {
        Self(Arc::new(value))
    }
}

impl Serialize for SharedRecord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SharedRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Record::deserialize(deserializer).map(Self::from)
    }
}
