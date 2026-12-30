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

//! Types whose values can name an entity.

use std::sync::OnceLock;

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;
use serde::de::DeserializeOwned;

use crate::scene::schema::traced_once;

/// Returns whether a value of `T` can name an entity, as its trace says.
fn names<T: DeserializeOwned>() -> bool {
    traced_once::<T>(&OnceLock::new(), "it", &[]).can_name_an_entity()
}

#[derive(serde::Deserialize)]
#[expect(dead_code, reason = "traced, never read")]
enum Order {
    Rest,
    Follow { whom: Option<(u32, EntityId)> },
}

/// Refuses every placeholder the trace answers.
struct Stubborn;

impl<'de> serde::Deserialize<'de> for Stubborn {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        u32::deserialize(from)?;
        Err(serde::de::Error::custom("never"))
    }
}

/// **A type naming an entity at any depth is found, and no other**; one the trace could not
/// read in full may name one.
#[test]
fn a_type_naming_an_entity_at_any_depth_is_found() {
    assert!(names::<EntityId>());
    assert!(names::<Vec<Order>>());
    assert!(names::<ScriptValue>());
    assert!(names::<(u32, Stubborn)>(), "not traced in full");
    assert!(!names::<(f32, Option<String>, Vec<[u32; 4]>)>());
}
