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

//! One run of the tracing deserializer behind [`schema_of`](super::schema_of):
//! it answers every request with a placeholder and writes the request down.
//!
//! See the book: reference/formats.md, "Snapshot layout".

mod deserializer;
mod trace_error;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde::de::{self, Visitor};

use super::access::Elements;
use super::expecting::{expected, STRUCT_VARIANT};
use super::progress::Progress;
use super::state::State;
use super::{Container, Format, Key};
pub(super) use trace_error::TraceError;

/// The owner of a map's entries.
pub(super) const MAP: Key = ("map", "");

/// Where a value sits: its path from the root, folded into one number.
///
/// The path is each container, the variant if any, and the position: the same
/// in every run, whatever the variants chosen, and different for any two places.
pub(super) type Slot = u64;

/// One run.
pub(super) struct Tracer<'s> {
    pub(super) state: &'s mut State,
    /// The containers being traced, outermost first.
    open: Vec<Key>,
    /// The enum variants being traced, outermost first.
    path: Vec<(Key, usize)>,
    /// How many containers deep the run is reading in shadow.
    ///
    /// A container met again inside itself is read for its smallest value, so
    /// the trace goes on past it; nothing read in shadow is written down.
    pub(super) shadow: usize,
    /// Where the value being read sits.
    pub(super) slot: Slot,
    /// The format of the value last read.
    pub(super) out: Format,
    /// The last placeholder answered: where, and how many it could have been.
    pub(super) answered: Option<(Slot, usize)>,
    /// The innermost variant whose payload refused what this run answered.
    pub(super) refused_in: Option<(Key, usize)>,
    /// The innermost field whose value refused what this run answered,
    /// described for a person.
    pub(super) refused_at: Option<String>,
    /// Whether the run ended on a question about an enum's variants: how many it has, or
    /// which one a name is of.
    pub(super) asked_variants: bool,
    /// Whether the value last read was the content of an adjacently tagged
    /// enum's unit variant, which holds nothing.
    pub(super) read_unit_variant: bool,
}

impl<'s> Tracer<'s> {
    /// Returns a run over what the earlier runs learned, `state`.
    pub(super) fn new(state: &'s mut State) -> Self {
        Self {
            state,
            open: Vec::new(),
            path: Vec::new(),
            shadow: 0,
            slot: 0,
            out: Format::Unknown,
            answered: None,
            refused_in: None,
            refused_at: None,
            asked_variants: false,
            read_unit_variant: false,
        }
    }
}

impl Tracer<'_> {
    /// Answers a primitive here: records its format and says which of its
    /// `choices` placeholders to give.
    fn primitive(&mut self, name: &'static str, choices: usize) -> usize {
        self.out = Format::Primitive(name);
        self.answered = Some((self.slot, choices));
        self.state
            .placeholders
            .get(&self.slot)
            .copied()
            .unwrap_or(0)
            .min(choices - 1)
    }

    /// Reads `count` elements of `owner` / `variant`, each in its own slot
    /// under this one, their formats in order.
    ///
    /// `names` are the fields' names when the elements are a struct's fields,
    /// empty for a tuple's.
    pub(super) fn elements<'de, V: Visitor<'de>>(
        &mut self,
        owner: Key,
        variant: &'static str,
        count: usize,
        names: &'static [&'static str],
        visitor: V,
    ) -> (Result<V::Value, TraceError>, Vec<Format>) {
        let mut formats = Vec::with_capacity(count);
        let parent = self.slot;
        // Serde's own name for a struct variant: the names it lists may be older ones.
        let expected = expected(&visitor);
        let described = expected.strip_prefix(STRUCT_VARIANT).unwrap_or(owner.0);
        let result = visitor.visit_seq(Elements {
            tracer: self,
            parent,
            owner,
            described,
            variant,
            names,
            next: 0,
            count,
            formats: &mut formats,
        });
        (result, formats)
    }

    /// Opens `key`: traced if it is not open, in shadow if it is.
    ///
    /// # Errors
    ///
    /// [`TraceError::Recursion`] if `key` is met again while in shadow: the type
    /// has no value that ends.
    fn enter(&mut self, key: Key) -> Result<Entered, TraceError> {
        if !self.open.contains(&key) {
            self.open.push(key);
            return Ok(Entered::Traced);
        }
        if self.shadow > 0 {
            self.out = Format::Named(key);
            return Err(TraceError::Recursion);
        }
        self.shadow += 1;
        Ok(Entered::Shadow)
    }

    fn leave(&mut self, key: Key, entered: Entered, container: Option<Container>) {
        match entered {
            Entered::Traced => {
                self.open.pop();
                if let Some(container) = container {
                    if self.shadow == 0 {
                        self.state.containers.insert(key, container);
                    }
                }
            }
            Entered::Shadow => self.shadow -= 1,
        }
        self.out = Format::Named(key);
    }

    /// Writes down `shape`, a shape only a self-describing input can read,
    /// unless one was met before.
    fn unsupported(&mut self, shape: impl FnOnce() -> String) {
        if self.state.unsupported.is_none() {
            self.state.unsupported = Some(shape());
        }
    }

    /// Runs `read` with the slot moved to `slot`.
    pub(super) fn at<R>(&mut self, slot: Slot, read: impl FnOnce(&mut Self) -> R) -> R {
        let parent = std::mem::replace(&mut self.slot, slot);
        let result = read(self);
        self.slot = parent;
        result
    }

    /// Chooses the variant of the enum `key`, of `variants`, this run reads,
    /// and says whether the enum is met inside itself.
    ///
    /// Outside itself, the next variant not traced yet, else one leading to an
    /// enum with such a variant, else one that ends; inside itself, one that ends.
    ///
    /// # Errors
    ///
    /// [`TraceError::Recursion`] when the enum, met inside itself, has no
    /// variant known to end.
    pub(super) fn choose(
        &mut self,
        key: Key,
        variants: &'static [&'static str],
    ) -> Result<(usize, bool), TraceError> {
        let inside_itself = self.open.contains(&key) || self.shadow > 0;
        let progress = self
            .state
            .enums
            .entry(key)
            .or_insert_with(|| Progress::new(variants));
        let first = (!variants.is_empty()).then_some(0);
        let chosen = if inside_itself {
            progress
                .ending()
                .or_else(|| (self.shadow > 0).then_some(first).flatten())
        } else {
            let (untraced, ending) = (progress.next_untraced(), progress.ending());
            untraced
                .or_else(|| self.state.toward_pending(key))
                .or(ending)
                .or(first)
        };
        match chosen {
            Some(index) => Ok((index, inside_itself)),
            None => {
                self.out = Format::Named(key);
                Err(TraceError::Recursion)
            }
        }
    }

    /// Reads which variant of the enum `key` is chosen, through `identify`: the one at `index`.
    ///
    /// Serde lists a variant's older names beside its own, so there may be more names
    /// than variants. The first index refused, or read as the variant before it, says how
    /// many variants there are; each name
    /// is then asked in turn which one it is of, a run each.
    ///
    /// # Errors
    ///
    /// The enum has no variant there, or this run asked a name.
    pub(super) fn identify<T>(
        &mut self,
        key: Key,
        index: usize,
        identify: impl FnOnce(Choice) -> Result<T, TraceError>,
    ) -> Result<T, TraceError> {
        let asked = self.state.enums.get(&key).and_then(Progress::unowned_name);
        let read = identify(match asked {
            Some(name) => Choice::Named(name),
            None => Choice::At(u32::try_from(index).unwrap_or(u32::MAX)),
        });
        let Some(progress) = self.state.enums.get_mut(&key) else {
            return read;
        };
        if asked.is_some() {
            progress.own(read.as_ref().ok());
            self.asked_variants = true;
            return Err(de::Error::custom("a name's variant, asked and answered"));
        }
        let is_there = read
            .as_ref()
            .is_ok_and(|variant| progress.identify(index, variant));
        if is_there {
            return read;
        }
        progress.end_at(index);
        self.asked_variants = true;
        read.and_then(|_| Err(de::Error::custom("a place past the enum's last variant")))
    }

    /// Opens variant `index` of the enum `key`, met outside itself: its payload
    /// is read next, and every enum it meets is reached from it.
    pub(super) fn open_variant(&mut self, key: Key, index: usize) {
        if let Some(progress) = self.state.enums.get_mut(&key) {
            if progress.failed.contains(&index) {
                progress.retried.insert(index);
            }
        }
        for outer in &self.path {
            self.state.reached.entry(*outer).or_default().insert(key);
        }
        self.open.push(key);
        self.path.push((key, index));
    }

    /// Closes variant `index` of the enum `key`, opened by [`Self::open_variant`],
    /// writing down how the read of its payload ended.
    pub(super) fn close_variant<T>(
        &mut self,
        key: Key,
        index: usize,
        result: &Result<T, TraceError>,
    ) {
        self.open.pop();
        self.path.pop();
        if self.asked_variants {
            // The run ended before the payload did: the variant was not tried.
            if let Some(progress) = self.state.enums.get_mut(&key) {
                progress.retried.remove(&index);
            }
            return;
        }
        match result {
            // A payload that refused a placeholder is tried again with the
            // next one; only one that recursed without end is set aside.
            Err(TraceError::Recursion) => {
                if let Some(progress) = self.state.enums.get_mut(&key) {
                    if progress.payloads[index].is_none() {
                        progress.failed.insert(index);
                    }
                }
            }
            Err(TraceError::Message(_)) if self.refused_in.is_none() => {
                self.refused_in = Some((key, index));
            }
            _ => {}
        }
    }
}

/// Returns the slot of position `index` of `owner` / `variant` under `parent`.
pub(super) fn child(parent: Slot, owner: Key, variant: &'static str, index: usize) -> Slot {
    let mut hasher = DefaultHasher::new();
    (parent, owner, variant, index).hash(&mut hasher);
    hasher.finish()
}

/// How a variant is asked for.
pub(super) enum Choice {
    /// By its place among the variants.
    At(u32),
    /// By one of its names.
    Named(&'static str),
}

/// How a container was entered.
#[derive(Clone, Copy)]
enum Entered {
    /// Traced, and written down.
    Traced,
    /// Met again inside itself: read in shadow.
    Shadow,
}
