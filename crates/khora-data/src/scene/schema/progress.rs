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

//! [`Progress`], what a schema trace knows of one enum's variants.

use std::collections::HashSet;

use super::Payload;

/// One enum's variants, and what is known of each.
pub(super) struct Progress {
    pub(super) variants: &'static [&'static str],
    pub(super) payloads: Vec<Option<Payload>>,
    /// Variants whose payload recursed with no way to end.
    pub(super) failed: HashSet<usize>,
    /// Failed variants tried again once another variant was known to end.
    pub(super) retried: HashSet<usize>,
    /// Variants whose payload refused every placeholder.
    pub(super) refused: HashSet<usize>,
}

impl Progress {
    pub(super) fn new(variants: &'static [&'static str]) -> Self {
        Self {
            variants,
            payloads: vec![None; variants.len()],
            failed: HashSet::new(),
            retried: HashSet::new(),
            refused: HashSet::new(),
        }
    }

    /// Returns a variant traced to the end: one an enum met inside itself can take.
    pub(super) fn ending(&self) -> Option<usize> {
        self.payloads.iter().position(Option::is_some)
    }

    /// Returns the next variant no run has traced yet, if one is worth a try.
    pub(super) fn next_untraced(&self) -> Option<usize> {
        let untraced =
            |index: &usize| self.payloads[*index].is_none() && !self.refused.contains(index);
        (0..self.variants.len())
            .filter(untraced)
            .find(|index| !self.failed.contains(index))
            .or_else(|| {
                self.ending()?;
                (0..self.variants.len())
                    .filter(untraced)
                    .find(|index| !self.retried.contains(index))
            })
    }
}
