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

//! The `QueryWalk`: what one run of a query iterates, decided when it starts.

use crate::ecs::{DomainBitset, SemanticDomain};

/// How a query iterates: within one domain, across domains, or over entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryMode {
    /// All requested components are in one domain: the matching pages are walked in order.
    Native,
    /// The components span several domains: one domain drives, peers are joined by bitset.
    Transversal,
    /// The query names no component, so no page can drive it: each live entity is visited once.
    EntityScan,
}

/// What one run of a query iterates: its mode, its driver and the pages it walks.
pub(crate) struct QueryWalk {
    /// How the query iterates.
    pub(crate) mode: QueryMode,
    /// The domain whose rows are walked.
    ///
    /// `None` for an entity scan, or when no component the query requires can be stored.
    pub(crate) driver_domain: Option<SemanticDomain>,
    /// The pages walked, in page order.
    pub(crate) pages: Vec<u32>,
    /// The entities present in every domain the query names, for a query over several.
    pub(crate) combined_bitset: Option<DomainBitset>,
    /// Whether a term finds its component of each entity elsewhere than on the page walked.
    ///
    /// Always but for a Native walk whose `Without` and `Option` terms are of its domain too.
    pub(crate) joins: bool,
}

impl QueryWalk {
    /// Creates a walk of `mode` that visits no page.
    pub(crate) fn without_pages(mode: QueryMode) -> Self {
        Self {
            mode,
            driver_domain: None,
            pages: Vec::new(),
            combined_bitset: None,
            joins: mode != QueryMode::Native,
        }
    }
}
