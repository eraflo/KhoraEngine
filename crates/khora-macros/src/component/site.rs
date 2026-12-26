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

//! [`Site`], where a `#[component(...)]` attribute sits, and the keys it takes there.

/// The keys of a component's type-level `#[component(...)]`.
const TYPE_KEYS: &[&str] = &[
    "domain",
    "provenance",
    "check",
    "layout",
    "formerly",
    "resumable",
    "no_serializable",
];

/// The keys of a field's `#[component(...)]`.
const FIELD_KEYS: &[&str] = &["skip", "formerly", "merge", "tolerance", "whole"];

/// Where a `#[component(...)]` attribute sits, which decides the keys it takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Site {
    /// On the component's type.
    Type,
    /// On one of its fields.
    Field,
}

impl Site {
    /// Returns the keys an attribute at this site takes.
    pub(super) fn keys(self) -> &'static [&'static str] {
        match self {
            Site::Type => TYPE_KEYS,
            Site::Field => FIELD_KEYS,
        }
    }

    /// Returns how a message names this site.
    pub(super) fn place(self) -> &'static str {
        match self {
            Site::Type => "the type",
            Site::Field => "a field",
        }
    }

    /// Returns the other site.
    pub(super) fn other(self) -> Site {
        match self {
            Site::Type => Site::Field,
            Site::Field => Site::Type,
        }
    }
}
