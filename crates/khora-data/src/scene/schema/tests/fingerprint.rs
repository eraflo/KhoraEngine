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

//! Fingerprints: the canonical text, its stability, and a changed field.

use super::*;

/// The canonical text of a small struct is fixed, and its fingerprint is that text's FNV-1a.
///
/// The text holds names, order and types, and nothing a build or a run could
/// change: no `TypeId`, no address, no Rust path.
#[test]
fn the_canonical_text_is_build_independent() {
    let schema = schema_of::<Pinned>();
    let text = schema.to_string();
    assert_eq!(
        text,
        "struct Pinned{id:u32,label:string,scale:option<f32>,tags:seq<bool>,\
         weights:map<string,f64>}"
    );
    assert_eq!(schema.fingerprint(), fnv1a_64(text.as_bytes()));
}

/// Tracing a type twice gives the same schema and the same fingerprint.
#[test]
fn a_fingerprint_is_stable() {
    assert_eq!(schema_of::<Pinned>(), schema_of::<Pinned>());
    assert_eq!(fingerprint::<Pinned>(), fingerprint::<Pinned>());
    let schema = schema_of::<Pinned>();
    assert_eq!(schema.fingerprint(), schema.fingerprint());
    assert_eq!(
        schema.fingerprint(),
        fnv1a_64(schema.to_string().as_bytes()),
        "the fingerprint hashes the canonical text"
    );
}

/// A schema traced once is kept in its cell: the second call returns it without tracing.
#[test]
fn traced_once_traces_into_its_cell_and_keeps_it() {
    let cell = std::sync::OnceLock::new();
    let schema = schema_of::<Pinned>();
    let expected = Traced {
        summary: TraceSummary {
            fingerprint: schema.fingerprint(),
            complete: schema.is_complete(),
            unsupported: None,
            stopped_at: None,
        },
        names_assets: false,
        asset_paths: Vec::new(),
        typing: Typing::new(schema, &[]),
    };

    assert_eq!(traced_once::<Pinned>(&cell, "Pinned", &[]), &expected);
    assert_eq!(cell.get(), Some(&expected));
    assert!(std::ptr::eq(
        traced_once::<Pinned>(&cell, "Pinned", &[]),
        cell.get().expect("traced")
    ));
}

mod base {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub a: u32,
        pub b: f32,
    }
}
mod field_renamed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub a: u32,
        pub c: f32,
    }
}
mod field_retyped {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub a: u32,
        pub b: f64,
    }
}
mod field_reordered {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub b: f32,
        pub a: u32,
    }
}
mod field_added {
    use super::*;
    #[derive(Deserialize)]
    pub struct Probe {
        pub a: u32,
        pub b: f32,
        pub c: bool,
    }
}
mod type_renamed {
    use super::*;
    #[derive(Deserialize)]
    pub struct Sonde {
        pub a: u32,
        pub b: f32,
    }
}

/// A field renamed, retyped, reordered or added — or the struct renamed —
/// is a different schema.
#[test]
fn a_changed_field_changes_the_fingerprint() {
    assert_differ::<base::Probe, field_renamed::Probe>("a field renamed");
    assert_differ::<base::Probe, field_retyped::Probe>("a field retyped");
    assert_differ::<base::Probe, field_reordered::Probe>("fields reordered");
    assert_differ::<base::Probe, field_added::Probe>("a field added");
    assert_differ::<base::Probe, type_renamed::Sonde>("the struct renamed");
}
