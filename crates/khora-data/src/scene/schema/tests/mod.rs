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

//! Tests of the schema tracer and of a schema's canonical text.
//!
//! Each change a schema must show is a pair of types with the same serde names
//! but for that one change, declared in sibling modules.

#![allow(dead_code)]

mod adjacent;
mod asset_paths;
mod asset_paths_edges;
mod canonical_text;
mod catch_all_variants;
mod enums;
mod incomplete;
mod inner_types;
mod naming_assets;
mod naming_entities;
mod read_by_shape;
mod recursion;
mod registrations;
mod renamed_variants;
mod root_fields;
mod trace_summary;
mod typing;
mod whose_older_name;

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use super::*;

/// Asserts `A` and `B` — the same type but for `change` — trace to different
/// schemas and canonical texts.
fn assert_differ<A: DeserializeOwned, B: DeserializeOwned>(change: &str) {
    let (a, b) = (schema_of::<A>(), schema_of::<B>());
    assert_ne!(a, b, "{change}: the schemas are equal");
    assert_ne!(
        a.to_string(),
        b.to_string(),
        "{change}: the canonical texts are equal"
    );
}

#[derive(Deserialize)]
struct Pinned {
    id: u32,
    label: String,
    scale: Option<f32>,
    tags: Vec<bool>,
    weights: BTreeMap<String, f64>,
}
