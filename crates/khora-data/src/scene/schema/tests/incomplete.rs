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

//! Traces that cannot finish: an identifier, a field refusing every placeholder.

use super::*;

mod identifier_field {
    use super::*;

    #[derive(Deserialize)]
    #[serde(field_identifier)]
    pub enum Key {
        Left,
        Right,
    }

    #[derive(Deserialize)]
    pub struct Keyed {
        pub key: Key,
    }
}

/// A value read as an identifier leaves the trace incomplete: only its first
/// choice is answered.
#[test]
fn a_value_read_as_an_identifier_leaves_the_trace_incomplete() {
    let schema = schema_of::<identifier_field::Keyed>();
    assert!(!schema.is_complete(), "{schema}");
}

mod stopped {
    use super::*;

    /// A colour written `#rrggbb`: it refuses every placeholder string.
    pub struct Hex;

    impl<'de> Deserialize<'de> for Hex {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = String::deserialize(deserializer)?;
            if text.len() == 7 && text.starts_with('#') {
                Ok(Self)
            } else {
                Err(serde::de::Error::custom("a colour is written #rrggbb"))
            }
        }
    }

    /// A value read by its shape, past the field the trace stops at.
    #[derive(Deserialize)]
    #[serde(untagged)]
    pub enum Loose {
        Number(u32),
        Text(String),
    }

    #[derive(Deserialize)]
    pub struct Tinted {
        pub tint: Hex,
        pub loose: Loose,
    }

    /// A variant whose field refuses every placeholder.
    #[derive(Deserialize)]
    pub enum Paint {
        Plain,
        Mixed { base: Hex },
    }
}

/// A trace stops at the first field refusing every placeholder, and names it.
///
/// The shape past that field is never seen, so the schema is incomplete with
/// no unsupported shape; a field inside a variant is named with its variant.
#[test]
fn stopped_at_names_the_field_whose_value_refused_every_placeholder() {
    let tinted = schema_of::<stopped::Tinted>();
    assert!(!tinted.is_complete());
    assert_eq!(tinted.unsupported_shape(), None);
    assert_eq!(tinted.stopped_at(), Some("the field `tint` of `Tinted`"));

    let paint = schema_of::<stopped::Paint>();
    assert!(!paint.is_complete());
    assert_eq!(
        paint.stopped_at(),
        Some("the field `base` of `Paint::Mixed`")
    );

    assert_eq!(schema_of::<u32>().stopped_at(), None);
}
