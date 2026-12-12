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

//! The `#[works]` output field: the outputs of every kind of work of a family.

use std::any::Any;
use std::marker::PhantomData;

use super::WorkRegistration;
use crate::lane::family::LaneFamily;
use crate::lane::guard::OutputRefusal;
use crate::lane::io::{Declaration, OutputSink};
use crate::lane::LaneError;

/// The outputs of every kind of work registered for the family `F`, one entry
/// per kind, in the order the kinds are done.
pub struct WorkOutputs<F> {
    kinds: Vec<(&'static WorkRegistration, Box<dyn Any + Send>)>,
    family: PhantomData<fn() -> F>,
}

impl<F: LaneFamily> WorkOutputs<F> {
    /// Returns each kind's outputs, kinds in order.
    pub(super) fn kinds_mut(&mut self) -> impl Iterator<Item = &mut Box<dyn Any + Send>> {
        self.kinds.iter_mut().map(|(_, outputs)| outputs)
    }

    /// Declares every kind registered for `F`'s outputs.
    pub(crate) fn declare(d: &mut Declaration) {
        for registration in WorkRegistration::in_order(F::AGENT) {
            (registration.declare_outputs)(d);
        }
    }

    /// Opens every kind registered for `F`'s outputs, in order.
    pub(crate) fn open(sink: &mut OutputSink<'_>) -> Result<Self, LaneError> {
        let mut kinds = Vec::new();
        for registration in WorkRegistration::in_order(F::AGENT) {
            kinds.push((registration, (registration.open)(sink)?));
        }
        Ok(Self {
            kinds,
            family: PhantomData,
        })
    }

    /// Commits every kind's outputs, in order.
    pub(crate) fn commit(self, sink: &mut OutputSink<'_>) -> Result<(), OutputRefusal> {
        for (registration, outputs) in self.kinds {
            (registration.commit)(outputs, sink)?;
        }
        Ok(())
    }
}
