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

//! [`State`], what the runs of one schema trace have learned.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::progress::Progress;
use super::tracer::Slot;
use super::{Container, Format, Key};

/// What the runs of one trace have learned.
#[derive(Default)]
pub(super) struct State {
    pub(super) containers: BTreeMap<Key, Container>,
    pub(super) enums: HashMap<Key, Progress>,
    /// Options answered `None`: a `Some` there always recursed. The inner
    /// format it was seen with.
    pub(super) none_at: HashMap<Slot, Format>,
    /// Maps answered empty: a value there always recursed. Their key and
    /// value formats.
    pub(super) empty_at: HashMap<Slot, (Format, Format)>,
    /// Places a placeholder was refused at, and which one to answer next.
    pub(super) placeholders: HashMap<Slot, usize>,
    /// The enums met under each traced variant of an enum, at any depth.
    pub(super) reached: HashMap<(Key, usize), HashSet<Key>>,
    /// The first shape met that only a self-describing input can read.
    pub(super) unsupported: Option<String>,
    /// The first field whose value refused every placeholder, described for a person.
    pub(super) stopped_at: Option<String>,
    /// Whether a value was read as an identifier: only its first choice is
    /// traced, so the trace is incomplete.
    pub(super) identifier_read: bool,
}

impl State {
    /// Returns a measure that grows whenever a run learns something.
    pub(super) fn learned(&self) -> usize {
        self.containers.len()
            + self.none_at.len()
            + self.empty_at.len()
            + self.placeholders.values().sum::<usize>()
            + self
                .enums
                .values()
                .map(|progress| {
                    progress.payloads.iter().flatten().count()
                        + progress.failed.len()
                        + progress.retried.len()
                        + progress.refused.len()
                })
                .sum::<usize>()
    }

    /// Returns the name of variant `index` of the enum `key`, empty for an enum not met.
    pub(super) fn variant_name(&self, key: Key, index: usize) -> &'static str {
        self.enums
            .get(&key)
            .and_then(|progress| progress.variants.get(index).copied())
            .unwrap_or("")
    }

    /// Returns whether some variant is still worth a run.
    pub(super) fn pending(&self) -> bool {
        self.enums
            .values()
            .any(|progress| progress.next_untraced().is_some())
    }

    /// Returns whether every variant of every enum met was traced.
    pub(super) fn every_variant_traced(&self) -> bool {
        self.enums
            .values()
            .all(|progress| progress.payloads.iter().all(Option::is_some))
    }

    /// Returns a traced variant of `key` under which an enum met still has a
    /// variant worth a run.
    pub(super) fn toward_pending(&self, key: Key) -> Option<usize> {
        let progress = self.enums.get(&key)?;
        (0..progress.variants.len()).find(|index| {
            progress.payloads[*index].is_some()
                && self.reached.get(&(key, *index)).is_some_and(|reached| {
                    reached.iter().any(|inner| {
                        self.enums
                            .get(inner)
                            .is_some_and(|inner| inner.next_untraced().is_some())
                    })
                })
        })
    }
}
