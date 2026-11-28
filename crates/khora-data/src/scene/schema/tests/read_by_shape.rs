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

//! Shapes read by their declared shape, or by what an input holds.

use super::*;

/// Types of each serde shape, read by their declared shape or by what an input holds.
mod shapes {
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(tag = "kind")]
    pub enum Internal {
        Held { count: u32 },
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    pub enum Untagged {
        Count(u32),
    }

    #[derive(Deserialize)]
    pub struct Inner {
        pub count: u32,
    }

    #[derive(Deserialize)]
    pub struct Flattened {
        #[serde(flatten)]
        pub inner: Inner,
        pub scale: f32,
    }

    #[derive(Deserialize)]
    pub enum Posed {
        Held {
            #[serde(flatten)]
            inner: Inner,
        },
    }

    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Adjacent {
        Held(u32),
        Empty,
    }

    #[derive(Deserialize)]
    pub enum External {
        Held(u32),
        Empty,
    }
}

/// An internally tagged enum, an untagged one and a flattened field (of a
/// struct or of a struct variant) are read by their shape: each schema names
/// the shape, and is incomplete.
#[test]
fn a_value_read_by_its_shape_names_the_shape_and_is_incomplete() {
    for (schema, named) in [
        (
            schema_of::<shapes::Internal>(),
            "internally tagged enum `Internal`",
        ),
        (schema_of::<shapes::Untagged>(), "untagged enum"),
        (
            schema_of::<shapes::Flattened>(),
            "`Flattened`, which flattens a field",
        ),
        (
            schema_of::<shapes::Posed>(),
            "`Posed::Held`, which flattens a field",
        ),
    ] {
        let shape = schema.unsupported_shape();
        assert!(
            shape.is_some_and(|shape| shape.contains(named)) && !schema.is_complete(),
            "{schema}: {shape:?} does not name {named}"
        );
    }
}

/// An externally or adjacently tagged enum is read by its declared shape:
/// its schema is complete and names no unsupported shape.
#[test]
fn a_tagged_enum_read_by_its_declared_shape_is_supported() {
    for schema in [
        schema_of::<shapes::External>(),
        schema_of::<shapes::Adjacent>(),
    ] {
        assert!(
            schema.unsupported_shape().is_none() && schema.is_complete(),
            "{schema}: {:?}",
            schema.unsupported_shape()
        );
    }
}
