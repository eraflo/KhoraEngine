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

//! The name of a type, a field or a variant in a record.

use std::borrow::Borrow;
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A name a record holds, copied for the cost of a count whatever its length.
///
/// The names of a value read from a file are the file's, each held once; those of a value
/// the engine writes are the code's own.
#[derive(Clone)]
pub struct RecordName(Text);

impl RecordName {
    /// Creates the name `text`, one the code holds.
    pub const fn fixed(text: &'static str) -> Self {
        Self(Text::Fixed(text))
    }

    /// Returns the name as text.
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Text::Fixed(text) => text,
            Text::Shared(text) => text,
        }
    }
}

impl Default for RecordName {
    fn default() -> Self {
        Self::fixed("")
    }
}

impl Deref for RecordName {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for RecordName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for RecordName {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl From<&str> for RecordName {
    fn from(text: &str) -> Self {
        Self(Text::Shared(text.into()))
    }
}

impl From<String> for RecordName {
    fn from(text: String) -> Self {
        Self(Text::Shared(text.into()))
    }
}

impl From<Arc<str>> for RecordName {
    fn from(text: Arc<str>) -> Self {
        Self(Text::Shared(text))
    }
}

impl From<RecordName> for String {
    fn from(name: RecordName) -> Self {
        name.as_str().to_owned()
    }
}

// Equal, ordered and hashed as the text, wherever it is held.
impl PartialEq for RecordName {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for RecordName {}

impl PartialEq<str> for RecordName {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for RecordName {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for RecordName {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other
    }
}

impl PartialOrd for RecordName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RecordName {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl Hash for RecordName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl std::fmt::Debug for RecordName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl std::fmt::Display for RecordName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self.as_str(), f)
    }
}

impl Serialize for RecordName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self)
    }
}

impl<'de> Deserialize<'de> for RecordName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::from)
    }
}

#[derive(Clone)]
enum Text {
    /// Of the code.
    Fixed(&'static str),
    Shared(Arc<str>),
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// **A name is its text, wherever it is held.** One of the code and one read from a file
    /// are one name, as a key, in an order and in a file.
    #[test]
    fn a_name_of_the_code_and_one_read_are_the_same_name() {
        let (fixed, read) = (RecordName::fixed("scale"), RecordName::from("scale"));
        assert_eq!(fixed, read);
        assert_eq!(fixed.cmp(&read), Ordering::Equal);
        let held = HashSet::from([fixed.clone()]);
        assert!(held.contains(&read) && held.contains("scale"));
        let written = serde_json::to_string(&fixed).expect("writes");
        assert_eq!(written, "\"scale\"");
        let back: RecordName = serde_json::from_str(&written).expect("reads");
        assert_eq!(back, fixed);
    }
}
