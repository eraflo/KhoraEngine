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

//! The `#[works]` input field: the inputs of every kind of work of a family.

use std::marker::PhantomData;
use std::time::Duration;

use super::fetched::FetchedWork;
use super::{WorkOutputs, WorkRegistration};
use crate::lane::family::LaneFamily;
use crate::lane::guard::InputRefusal;
use crate::lane::io::{Declaration, InputSource};

/// The inputs of every kind of work registered for the family `F`, one entry
/// per kind, in the order the kinds are done.
pub struct Works<'f, F> {
    kinds: Vec<Box<dyn FetchedWork<'f> + 'f>>,
    family: PhantomData<fn() -> F>,
}

impl<'f, F: LaneFamily> Works<'f, F> {
    /// Returns what each unit waiting costs, one list per kind, kinds in order.
    pub fn units(&self) -> Vec<Vec<Duration>> {
        self.kinds.iter().map(|kind| kind.units()).collect()
    }

    /// Does the first `counts[i]` units of the `i`-th kind, writing into `outputs`.
    ///
    /// A kind with no count, or a count of zero, does nothing.
    pub fn run(&mut self, counts: &[usize], outputs: &mut WorkOutputs<F>) {
        for ((kind, count), outputs) in self.kinds.iter_mut().zip(counts).zip(outputs.kinds_mut()) {
            if *count > 0 {
                kind.run(*count, outputs.as_mut());
            }
        }
    }

    /// Gives back to `src` what each kind's `#[take]` fields still hold.
    pub fn give_back(self, src: &mut InputSource<'f>) {
        for kind in self.kinds {
            kind.give_back(src);
        }
    }

    /// Declares every kind registered for `F`'s inputs.
    pub(crate) fn declare(d: &mut Declaration) {
        for registration in WorkRegistration::in_order(F::AGENT) {
            (registration.declare_inputs)(d);
        }
    }

    /// Fetches every kind registered for `F`'s inputs, in order, leaving their
    /// takes to the outer fetch.
    pub(crate) fn fetch(src: &mut InputSource<'f>) -> Result<Self, InputRefusal> {
        let mut kinds = Vec::new();
        for registration in WorkRegistration::in_order(F::AGENT) {
            kinds.push((registration.fetch)(src)?);
        }
        Ok(Self {
            kinds,
            family: PhantomData,
        })
    }
}
