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

//! One kind of work, registered for its family.

use std::any::Any;

use super::fetched::{self, FetchedWork};
use super::Work;
use crate::agent::gorna::AgentId;
use crate::lane::family::LaneFamily;
use crate::lane::guard::{InputRefusal, OutputRefusal};
use crate::lane::io::{Declaration, InputSource, OutputSink};
use crate::lane::LaneError;

/// Fetches a kind's inputs, erased.
pub(super) type FetchFn =
    for<'f> fn(&mut InputSource<'f>) -> Result<Box<dyn FetchedWork<'f> + 'f>, InputRefusal>;
/// Opens a kind's outputs, erased.
pub(super) type OpenFn = for<'f> fn(&mut OutputSink<'f>) -> Result<Box<dyn Any + Send>, LaneError>;
/// Commits a kind's outputs, erased.
pub(super) type CommitFn =
    for<'f> fn(Box<dyn Any + Send>, &mut OutputSink<'f>) -> Result<(), OutputRefusal>;

/// One kind of work, registered for its family by [`register_work!`](crate::register_work).
pub struct WorkRegistration {
    /// The family doing the work.
    pub family: AgentId,
    /// The kind's name.
    pub name: &'static str,
    /// The names of the kinds of the same family done before this one.
    pub after: &'static [&'static str],
    /// Declares the kind's inputs.
    pub(super) declare_inputs: fn(&mut Declaration),
    /// Declares the kind's outputs.
    pub(super) declare_outputs: fn(&mut Declaration),
    /// Fetches the kind's inputs, leaving their takes to the outer fetch.
    pub(super) fetch: FetchFn,
    /// Opens the kind's outputs for one record.
    pub(super) open: OpenFn,
    /// Commits the kind's outputs.
    pub(super) commit: CommitFn,
}

impl WorkRegistration {
    /// Returns the registration of the kind `W`.
    pub const fn of<W: Work>() -> Self {
        Self {
            family: <W::Family as LaneFamily>::AGENT,
            name: W::NAME,
            after: W::AFTER,
            declare_inputs: fetched::declare_inputs::<W>,
            declare_outputs: fetched::declare_outputs::<W>,
            fetch: fetched::fetch::<W>,
            open: fetched::open::<W>,
            commit: fetched::commit::<W>,
        }
    }

    /// Returns every kind registered for `family`, in the order they are done.
    ///
    /// A kind comes after every kind of each name its `after` gives; kinds free
    /// to go in either order go by name. An `after` naming no kind of the
    /// family is met. When the kinds left all wait on each other, the first by
    /// name among those on a cycle of `after` goes, and the rest follow their
    /// `after` again: a kind that only waits on a cycle still comes after it.
    pub fn in_order(family: AgentId) -> Vec<&'static WorkRegistration> {
        let mut left: Vec<&'static WorkRegistration> = inventory::iter::<WorkRegistration>
            .into_iter()
            .filter(|registration| registration.family == family)
            .collect();
        left.sort_by_key(|registration| registration.name);
        let mut order: Vec<&'static WorkRegistration> = Vec::with_capacity(left.len());
        while !left.is_empty() {
            let next = (0..left.len())
                .find(|index| waits_on(&left, *index).is_empty())
                .or_else(|| (0..left.len()).find(|index| on_a_cycle(&left, *index)))
                .unwrap_or(0);
            order.push(left.remove(next));
        }
        order
    }
}

/// Returns the kinds left that the kind `index` of `left` still waits on.
fn waits_on(left: &[&'static WorkRegistration], index: usize) -> Vec<usize> {
    (0..left.len())
        .filter(|other| *other != index && left[index].after.contains(&left[*other].name))
        .collect()
}

/// Returns whether the kind `index` of `left` waits, through the kinds left,
/// on itself.
fn on_a_cycle(left: &[&'static WorkRegistration], index: usize) -> bool {
    let mut seen = vec![false; left.len()];
    let mut stack = waits_on(left, index);
    while let Some(kind) = stack.pop() {
        if kind == index {
            return true;
        }
        if !std::mem::replace(&mut seen[kind], true) {
            stack.extend(waits_on(left, kind));
        }
    }
    false
}

inventory::collect!(WorkRegistration);

/// Registers the kind of work `$work` for its family.
///
/// ```ignore
/// register_work!(DecodeWork);
/// ```
#[macro_export]
macro_rules! register_work {
    ($work:ty) => {
        $crate::__inventory::submit! {
            $crate::lane::work::WorkRegistration::of::<$work>()
        }
    };
}
