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

//! Adjacently tagged enums.

use super::*;

mod adjacent_base {
    use super::*;
    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Adjacent {
        Held(u32),
        Other(u32),
    }
}
mod adjacent_changed {
    use super::*;
    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Adjacent {
        Held(u32),
        Other(String),
    }
}

/// An adjacently tagged enum is traced in every variant: a change to its
/// second variant's payload moves the fingerprint, or the trace is incomplete.
#[test]
fn an_adjacently_tagged_enum_traces_every_variant() {
    let schema = schema_of::<adjacent_base::Adjacent>();
    assert!(
        !schema.is_complete() || schema.to_string().contains("Other"),
        "a variant left untraced in a complete schema: {schema}"
    );
    assert_differ::<adjacent_base::Adjacent, adjacent_changed::Adjacent>(
        "the second variant of an adjacently tagged enum",
    );
}

mod adjacent_forms {
    use super::*;
    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Signal {
        Off,
        Level(u32),
        Pair(u8, String),
    }

    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Posed {
        Still,
        Held { at: f32 },
    }
}

/// An adjacently tagged enum's text names each variant and its content, a
/// unit variant holding none, as the positional reader reads them.
#[test]
fn an_adjacently_tagged_enum_names_each_variant_and_its_content() {
    let schema = schema_of::<adjacent_forms::Signal>();
    assert!(schema.is_complete(), "{schema}");
    assert_eq!(
        schema.to_string(),
        "enum Signal{Off,Level(u32),Pair(tuple(u8,string))}"
    );
}

/// A struct variant of an adjacently tagged enum is read by its shape: the
/// schema names it and is incomplete.
#[test]
fn an_adjacently_tagged_struct_variant_is_read_by_its_shape() {
    let schema = schema_of::<adjacent_forms::Posed>();
    assert!(
        !schema.is_complete()
            && schema
                .unsupported_shape()
                .is_some_and(|shape| shape.contains("struct variant Posed::Held")),
        "{schema}: {:?}",
        schema.unsupported_shape()
    );
}

mod adjacent_recursive {
    use super::*;

    #[derive(Deserialize)]
    #[serde(tag = "kind", content = "value")]
    pub enum Tree {
        Node(Box<Tree>, Box<Tree>),
        Leaf(u8),
    }
}

/// An adjacently tagged enum that contains itself, its recursive variant
/// first, traces in finite time and in every variant.
#[test]
fn a_recursive_adjacently_tagged_enum_terminates() {
    let schema = schema_of::<adjacent_recursive::Tree>();
    assert!(schema.is_complete(), "{schema}");
    let text = schema.to_string();
    assert!(
        text.contains("Node(tuple(Tree,Tree))") && text.contains("Leaf(u8)"),
        "{text}"
    );
}
