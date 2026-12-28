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

//! [`LeafPath`], where a value sits inside a component.

use serde::de::{Error, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The key a file names a variant's step by.
const VARIANT: &str = "variant";

/// The steps from a component down to one of its values; empty for the whole component.
///
/// Displays as a report names a place: `translation`, `light_type.Point.range`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LeafPath(pub Vec<LeafStep>);

impl std::fmt::Display for LeafPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, LeafStep::Field(name) | LeafStep::Variant(name)) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            f.write_str(name)?;
        }
        Ok(())
    }
}

/// One step of a [`LeafPath`]: a file writes a field as its name, a variant as `{"variant": name}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LeafStep {
    /// Into a struct's field, by name.
    Field(String),
    /// Into what an enum's variant carries, by the variant's name.
    Variant(String),
}

impl Serialize for LeafStep {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Field(name) => serializer.serialize_str(name),
            Self::Variant(name) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry(VARIANT, name)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for LeafStep {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StepVisitor;

        impl<'de> Visitor<'de> for StepVisitor {
            type Value = LeafStep;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "a field's name, or {{\"{VARIANT}\": name}}")
            }

            fn visit_str<E: Error>(self, name: &str) -> Result<LeafStep, E> {
                Ok(LeafStep::Field(name.to_owned()))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<LeafStep, A::Error> {
                let step = map.next_entry::<String, String>()?;
                match (step, map.next_key::<String>()?) {
                    (Some((key, name)), None) if key == VARIANT => Ok(LeafStep::Variant(name)),
                    _ => Err(Error::custom(format!(
                        "a step holds `{VARIANT}` and nothing else"
                    ))),
                }
            }
        }

        deserializer.deserialize_any(StepVisitor)
    }
}
