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

//! An agent's identity: the name its family declares.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use crate::sync::LockExt;

/// An agent's identity: its name, which its family declares
/// ([`LaneFamily::AGENT`](crate::lane::family::LaneFamily::AGENT)).
///
/// The core knows no agent: a family names itself where it lives, and boot
/// refuses two families with one name. Agents compare, hash and order by
/// their name, so a decision journal reads the same from one build to the
/// next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentId(&'static str);

impl AgentId {
    /// Returns the agent named `name`.
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }

    /// Returns the agent's name.
    pub fn name(&self) -> &'static str {
        self.0
    }
}

impl std::fmt::Display for AgentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl Serialize for AgentId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for AgentId {
    /// Reads an agent back by name; each name read is kept once, for the program's life.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(Self(kept_name(name)))
    }
}

/// Returns `name` for the program's life, the same one each time it is read.
fn kept_name(name: String) -> &'static str {
    static READ: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let mut read = READ.lock_recovered();
    if let Some(kept) = read.get(name.as_str()) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.into_boxed_str());
    read.insert(kept);
    kept
}
