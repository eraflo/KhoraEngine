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

//! One kind of work's inputs and outputs, reached without its type.
//!
//! Each kind's functions are monomorphised in its registration; the inputs
//! fetched are a [`FetchedWork`], the outputs a box its own functions open and
//! commit, so nothing outside the kind ever names its types.

use std::any::Any;
use std::time::Duration;

use super::Work;
use crate::lane::guard::{InputRefusal, OutputRefusal};
use crate::lane::io::{Declaration, InputSource, LaneInputs, LaneOutputs, OutputSink};
use crate::lane::LaneError;

/// One kind's inputs, fetched for a run.
pub trait FetchedWork<'f> {
    /// Returns what each unit waiting costs, in the order units are done.
    fn units(&self) -> Vec<Duration>;
    /// Does the first `count` units, writing into the kind's own `outputs`.
    fn run(&mut self, count: usize, outputs: &mut (dyn Any + Send));
    /// Gives back to `src` what the kind's `#[take]` fields still hold.
    fn give_back(self: Box<Self>, src: &mut InputSource<'f>);
}

/// The inputs of the kind `W`.
struct Fetched<'f, W: Work>(W::Inputs<'f>);

impl<'f, W: Work> FetchedWork<'f> for Fetched<'f, W> {
    fn units(&self) -> Vec<Duration> {
        W::units(&self.0)
    }

    fn run(&mut self, count: usize, outputs: &mut (dyn Any + Send)) {
        match outputs.downcast_mut::<W::Outputs>() {
            Some(outputs) => W::run(count, &mut self.0, outputs),
            None => log::error!(
                "the work `{}` was handed another kind's outputs; its {count} units wait",
                W::NAME
            ),
        }
    }

    fn give_back(self: Box<Self>, src: &mut InputSource<'f>) {
        self.0.give_back(src);
    }
}

/// Declares the inputs of the kind `W`.
pub(super) fn declare_inputs<W: Work>(d: &mut Declaration) {
    <W::Inputs<'static> as LaneInputs<'static>>::declare(d);
}

/// Declares the outputs of the kind `W`.
pub(super) fn declare_outputs<W: Work>(d: &mut Declaration) {
    <W::Outputs as LaneOutputs<'static>>::declare(d);
}

/// Fetches the inputs of the kind `W`, leaving their takes to the outer fetch.
pub(super) fn fetch<'f, W: Work>(
    src: &mut InputSource<'f>,
) -> Result<Box<dyn FetchedWork<'f> + 'f>, InputRefusal> {
    let inputs = <W::Inputs<'f> as LaneInputs<'f>>::fetch_fields(src)?;
    Ok(Box::new(Fetched::<'f, W>(inputs)))
}

/// Opens the outputs of the kind `W` for one record.
pub(super) fn open<'f, W: Work>(
    sink: &mut OutputSink<'f>,
) -> Result<Box<dyn Any + Send>, LaneError> {
    Ok(Box::new(<W::Outputs as LaneOutputs<'f>>::open(sink)?))
}

/// Commits the outputs of the kind `W`.
pub(super) fn commit<'f, W: Work>(
    outputs: Box<dyn Any + Send>,
    sink: &mut OutputSink<'f>,
) -> Result<(), OutputRefusal> {
    match outputs.downcast::<W::Outputs>() {
        Ok(outputs) => <W::Outputs as LaneOutputs<'f>>::commit(*outputs, sink),
        Err(_) => {
            log::error!(
                "the work `{}` was handed another kind's outputs to commit",
                W::NAME
            );
            Ok(())
        }
    }
}
