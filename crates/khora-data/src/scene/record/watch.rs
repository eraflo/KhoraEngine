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

//! What a read did, noted as it happens on a tree that mirrors the record.
//!
//! Guessed afterwards from the values, it would go wrong where it matters: a
//! dropped `false` looks like a defaulted `false`.

use super::ReportEntry;

pub(super) use super::blind::Blind;
pub(super) use super::tree::Tree;

/// How the reader got from a value to one inside it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Step {
    /// A struct field, or a map entry's value under a string key, by its place there.
    Field(usize),
    /// An element of a sequence.
    Index(usize),
    /// A map entry's value, under a key that is not a string, by its place there.
    Entry(usize),
    /// A map entry's key.
    KeyOf,
    /// What an enum variant carries.
    Variant,
}

/// Something the reader did at one value.
#[derive(Debug, Clone)]
pub(super) enum Event {
    /// Read as a struct declaring these names (canonical names and aliases).
    Fields(&'static [&'static str]),
    /// Skipped: the code has nowhere to put it.
    Ignored,
    /// A number read at another kind than it was written as, without loss.
    Widened,
    /// A struct read from a sequence: its fields by position.
    Positional,
    /// What reading an asset reference's local source adapted, at a path within the reference.
    Reported(Box<ReportEntry>),
}

/// Where the reader notes what it does.
pub(super) trait Watcher {
    /// Returns the node for the value reached from `parent` by `step`.
    fn child(&mut self, parent: usize, step: Step) -> usize;
    /// Notes `event` at `node`.
    fn note(&mut self, node: usize, event: Event);
}
