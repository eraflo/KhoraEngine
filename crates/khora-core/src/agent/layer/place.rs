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

//! A family's place in the frame: the installed, staged and kept layers, the
//! wakes, the run and its report. The scheduler and the agents' tests share it.

use std::time::{Duration, Instant};

use super::preparations::Preparations;
use super::{Layer, LayerRun, Wake};
use crate::agent::contention::Contention;
use crate::agent::gorna::protocol::{Envelope, Epoch, Report};
use crate::agent::gorna::{AgentId, StrategyId};
use crate::gpu::GpuSetup;
use crate::lane::cost::{Cost, PerDevice};
use crate::lane::io::TargetKey;
use crate::EngineContext;

/// How many epochs a layer swapped out is kept ready before it is shut down.
///
/// Each allocation lent counts one down; a layer with none left is shut down
/// at the next frame start.
pub const KEEP_EPOCHS: u32 = 3;

/// What the agent lent its installed layer: the terms every run is made on.
///
/// The agent's part (every field but `quote`) applies to the installed layer
/// at once, even while another layer is on its way in, so reports answer the
/// epoch lent. The row's part, `quote`, applies from that row's swap.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Terms {
    /// The epoch the agent runs in.
    pub epoch: Epoch,
    /// The envelope the DCC lent; `None` limits nothing, kept layers' memory included.
    pub envelope: Option<Envelope>,
    /// The time lent to a `#[budget]` lane: the envelope's, on its busiest device.
    ///
    /// `None` while nothing was lent.
    pub budget: Option<Duration>,
    /// The simulated time one run advances, for a fixed-step family.
    pub fixed_step: Option<Duration>,
    /// Whether the row is the floor, run because no row fitted the envelope.
    pub over_budget: bool,
    /// The row's quote when the agent last quoted every row: its drift's base.
    ///
    /// `None` when it was not quoted then; the layer's first run sets the base.
    pub quote: Option<Cost>,
    /// When the agent last quoted every row; `None` before it ever did.
    pub quoted_at: Option<Instant>,
    /// The frame's target key then; `None` when the family reads no target.
    pub target: Option<TargetKey>,
}

impl Terms {
    /// Returns `lent` with the row's part of these terms (`quote`) kept.
    fn lending(&self, lent: &Terms) -> Terms {
        Terms {
            quote: self.quote,
            ..lent.clone()
        }
    }
}

/// A layer at the place, with its preparation time until its first run reports it.
struct Held {
    layer: Box<dyn Layer>,
    switch: Option<Duration>,
}

/// Where a place's installed layer is.
enum Home {
    /// Nothing is installed.
    Empty,
    /// The layer is at the place.
    In(Held),
    /// The layer of this row is checked out for a run off the frame.
    Out(StrategyId),
}

impl Home {
    /// Returns the installed layer while it is at the place.
    fn held(&self) -> Option<&Held> {
        match self {
            Self::In(held) => Some(held),
            Self::Empty | Self::Out(_) => None,
        }
    }

    /// Returns the installed layer to run, while it is at the place.
    fn held_mut(&mut self) -> Option<&mut Held> {
        match self {
            Self::In(held) => Some(held),
            Self::Empty | Self::Out(_) => None,
        }
    }
}

/// A layer swapped out and kept ready, with the epochs it has left.
struct Kept {
    layer: Box<dyn Layer>,
    epochs: u32,
}

/// What the last run of a place gave back, read by its agent between wakes.
#[derive(Debug, Clone, Default)]
pub struct LastRun {
    /// The report the run published; `None` before any run.
    pub report: Option<Report>,
    /// The cost of every level of the layer's lane on that run's inputs, in
    /// level order; empty when the inputs were refused.
    pub costs: Vec<Cost>,
}

/// A family's place in the frame (its phase and pass slot), where one [`Layer`] is installed.
///
/// Holds the installed, staged and kept layers, the wakes gathered and the
/// [`Terms`] lent. Shared by the agent and the scheduler as
/// `Arc<Mutex<Place>>`. Lock order: an agent's lock, then its place's, never
/// the other way round.
pub struct Place {
    agent: AgentId,
    /// Where the installed layer is.
    home: Home,
    staged: Option<Held>,
    /// Oldest first.
    kept: Vec<Kept>,
    wakes: Vec<Wake>,
    terms: Terms,
    /// The terms set while a layer was staged: they are the staged layer's,
    /// and apply from its swap.
    staged_terms: Option<Terms>,
    last: LastRun,
    /// The layers being prepared off the frame.
    preparations: Preparations,
}

impl Place {
    /// Returns the place of `agent`'s family, empty, with a [`Wake::FirstFrame`] waiting.
    ///
    /// The first event pass so wakes the agent to install a layer before the
    /// first run.
    pub fn new(agent: AgentId) -> Self {
        Self {
            agent,
            home: Home::Empty,
            staged: None,
            kept: Vec::new(),
            wakes: vec![Wake::FirstFrame],
            terms: Terms::default(),
            staged_terms: None,
            last: LastRun::default(),
            preparations: Preparations::default(),
        }
    }

    /// Checks the installed layer out for one run off the frame.
    ///
    /// `None` while nothing is installed or it is out already. Until it is
    /// checked in, the place swaps in no staged layer and runs nothing.
    pub fn check_out(&mut self) -> Option<CheckedOut> {
        let row = self.home.held()?.layer.row();
        let Home::In(held) = std::mem::replace(&mut self.home, Home::Out(row)) else {
            return None;
        };
        Some(CheckedOut {
            held,
            terms: self.terms.clone(),
        })
    }

    /// Takes back the layer `out` held and reports its `run` as [`run`](Self::run) does.
    ///
    /// A layer staged while it was out waits for the next frame start.
    pub fn check_in(&mut self, out: CheckedOut, run: LayerRun) -> Report {
        let CheckedOut { mut held, terms } = out;
        let row = held.layer.row();
        let level = held.layer.level();
        let switch = held.switch.take();
        self.home = Home::In(held);
        self.report(row, level, &terms, switch, run)
    }

    /// Returns whether the installed layer is checked out for a run off the frame.
    pub fn is_out(&self) -> bool {
        matches!(self.home, Home::Out(_))
    }

    /// Returns the row of the layer installed, if one is.
    pub fn installed_row(&self) -> Option<StrategyId> {
        match &self.home {
            Home::Empty => None,
            Home::In(held) => Some(held.layer.row()),
            Home::Out(row) => Some(*row),
        }
    }

    /// Returns the row of the layer staged for the next frame start, if one is.
    pub fn staged_row(&self) -> Option<StrategyId> {
        self.staged.as_ref().map(|held| held.layer.row())
    }

    /// Returns the rows of the layers kept ready, oldest first, with the epochs each has left.
    pub fn kept(&self) -> Vec<(StrategyId, u32)> {
        self.kept
            .iter()
            .map(|kept| (kept.layer.row(), kept.epochs))
            .collect()
    }

    /// Returns the wakes gathered since the agent was last woken, oldest first.
    pub fn wakes(&self) -> &[Wake] {
        &self.wakes
    }

    /// Adds `why` to the wakes the agent is woken for at the next event pass.
    pub fn raise(&mut self, why: Wake) {
        self.wakes.push(why);
    }

    /// Takes the wakes gathered, for the event pass to hand the agent.
    pub fn take_wakes(&mut self) -> Vec<Wake> {
        std::mem::take(&mut self.wakes)
    }

    /// Returns the terms the installed layer runs on.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// Sets the terms the installed layer runs on, from its next run.
    ///
    /// While a layer is staged or being prepared, the terms are that layer's
    /// from its swap; the installed layer takes their agent's part at once
    /// and keeps its own row's part until then.
    ///
    /// A fixed step of zero in `terms` is refused, as by
    /// [`set_fixed_step`](Self::set_fixed_step): the step held is kept.
    pub fn set_terms(&mut self, mut terms: Terms) {
        if self.refuses_step(terms.fixed_step) {
            terms.fixed_step = self.terms.fixed_step;
        }
        if self.staged.is_some() || self.preparations.pending_row().is_some() {
            self.terms = self.terms.lending(&terms);
            self.staged_terms = Some(terms);
        } else {
            self.terms = terms;
        }
    }

    /// Returns the step the scheduler sub-steps a fixed-step family by, read each frame.
    pub fn fixed_step(&self) -> Option<Duration> {
        self.terms.fixed_step
    }

    /// Sets the step of the installed layer and of one on its way in.
    ///
    /// A fixed step is longer than zero: a step of zero is refused, logged as a
    /// warning, and the step held is kept. `None` runs the family every frame.
    pub fn set_fixed_step(&mut self, step: Option<Duration>) {
        if self.refuses_step(step) {
            return;
        }
        self.terms.fixed_step = step;
        if let Some(staged) = self.staged_terms.as_mut() {
            staged.fixed_step = step;
        }
    }

    /// Returns whether `step` is a fixed step of zero, which no place holds, and
    /// logs the refusal.
    fn refuses_step(&self, step: Option<Duration>) -> bool {
        let zero = step.is_some_and(|step| step.is_zero());
        if zero {
            log::warn!(
                "the place of {} refused a fixed step of zero; it keeps {:?}",
                self.agent,
                self.terms.fixed_step
            );
        }
        zero
    }

    /// Returns what the last run gave back: its report and the costs it found.
    pub fn last_run(&self) -> &LastRun {
        &self.last
    }

    /// Stages `layer`, prepared in `switch`, to be swapped in at the next frame start.
    ///
    /// Into an empty place it is installed at once. A layer staged before and
    /// never swapped in is kept ready. A preparation asked for before is
    /// dropped if waiting, and its layer kept if under way.
    pub fn stage(&mut self, layer: Box<dyn Layer>, switch: Duration) {
        self.preparations.forget();
        self.stage_held(layer, switch);
    }

    fn stage_held(&mut self, layer: Box<dyn Layer>, switch: Duration) {
        let mut held = Held {
            layer,
            switch: Some(switch),
        };
        if matches!(self.home, Home::Empty) {
            held.layer.installed();
            self.home = Home::In(held);
            return;
        }
        if let Some(previous) = self.staged.replace(held) {
            self.keep(previous.layer);
        }
    }

    /// Stages the kept layer of `row` again, preparing nothing; returns whether one was found.
    ///
    /// The installed layer's row unstages what was staged, keeping it ready;
    /// the staged layer's row changes nothing. Once found, a preparation
    /// asked for before stops being wanted.
    pub fn reinstate(&mut self, row: StrategyId) -> bool {
        let found = self.installed_row() == Some(row)
            || self.staged_row() == Some(row)
            || self.kept.iter().any(|kept| kept.layer.row() == row);
        if !found {
            return false;
        }
        self.preparations.forget();
        if self.installed_row() == Some(row) {
            if let Some(staged) = self.staged.take() {
                self.keep(staged.layer);
            }
            // The row's part was the staged layer's; the agent's part
            // applies already.
            self.staged_terms = None;
            return true;
        }
        if self.staged_row() == Some(row) {
            return true;
        }
        let Some(index) = self.kept.iter().rposition(|kept| kept.layer.row() == row) else {
            return false;
        };
        let kept = self.kept.remove(index);
        self.stage_held(kept.layer, Duration::ZERO);
        true
    }

    /// Leaves `preparation` for its runner to [`take`](Self::take_preparation).
    ///
    /// The installed layer runs on meanwhile. Its row becomes the one wanted:
    /// it replaces a preparation still waiting, and the layer of one under
    /// way is kept ready once it ends.
    pub fn request_preparation(&mut self, preparation: super::Preparation) {
        // A layer staged before is not the one wanted any more.
        if let Some(staged) = self.staged.take() {
            self.keep(staged.layer);
        }
        self.preparations.request(preparation);
    }

    /// Takes the preparation waiting at the place, for its runner; `None`
    /// while none waits.
    pub fn take_preparation(&mut self) -> Option<super::Preparation> {
        self.preparations.take()
    }

    /// Returns the row of the preparation the place waits for, waiting or under way.
    pub fn pending_row(&self) -> Option<StrategyId> {
        self.preparations.pending_row()
    }

    /// Takes back what a preparation gave: staged if its row is still wanted, kept otherwise.
    ///
    /// A preparation that gave no layer raises [`Wake::PrepareFailed`] for its
    /// row when that row was wanted.
    pub fn prepared(&mut self, prepared: super::PreparedLayer) {
        let row = prepared.row();
        let outcome = prepared.into_outcome();
        let wanted = self.preparations.ended(row, outcome.is_ok());
        match outcome {
            Ok((layer, took)) if wanted => self.stage_held(layer, took),
            Ok((layer, _)) => self.keep(layer),
            Err(message) => {
                log::warn!(
                    "the layer of row {row:?} of `{}` could not be prepared: {message}",
                    self.agent
                );
                if wanted {
                    // The terms were the failed layer's: the agent sets new
                    // ones when it chooses again.
                    if self.staged.is_none() {
                        self.staged_terms = None;
                    }
                    self.raise(Wake::PrepareFailed(row));
                }
            }
        }
    }

    /// Records an allocation lent to the agent for `epoch`.
    ///
    /// Raises [`Wake::Allocated`] and counts one epoch down on every kept layer.
    pub fn lent(&mut self, epoch: Epoch) {
        let _ = epoch;
        self.raise(Wake::Allocated);
        for kept in &mut self.kept {
            kept.epochs = kept.epochs.saturating_sub(1);
        }
    }

    /// Swaps the staged layer in at a frame start, keeping the one it replaces.
    ///
    /// Shuts down, with `gpu`, every kept layer with no epoch left and, oldest
    /// first, those the envelope's memory cannot hold beside the installed one.
    pub fn start_frame(&mut self, gpu: &mut GpuSetup<'_>) {
        // A layer out for a run off the frame is swapped once it is back.
        if !self.is_out() {
            self.swap_staged();
        }
        self.shut_down_spent(gpu);
    }

    fn swap_staged(&mut self) {
        if let Some(mut staged) = self.staged.take() {
            staged.layer.installed();
            if let Home::In(old) = std::mem::replace(&mut self.home, Home::In(staged)) {
                self.keep(old.layer);
            }
            if let Some(terms) = self.staged_terms.take() {
                self.terms = terms;
            }
        }
    }

    fn shut_down_spent(&mut self, gpu: &mut GpuSetup<'_>) {
        let mut index = 0;
        while index < self.kept.len() {
            if self.kept[index].epochs == 0 {
                self.kept.remove(index).layer.shutdown(gpu);
            } else {
                index += 1;
            }
        }
        if let Some(envelope) = self.terms.envelope {
            while !self.kept.is_empty() && !self.memory_fits(&envelope) {
                self.kept.remove(0).layer.shutdown(gpu);
            }
        }
    }

    /// Runs the installed layer on the terms and returns its report.
    ///
    /// Keeps the wake it raised. The health is the lesser of its time ratio
    /// and the share it did. `None`, running nothing, while nothing is installed.
    pub fn run(&mut self, context: &mut EngineContext<'_>) -> Option<Report> {
        let held = self.home.held_mut()?;
        let run = held.layer.run(&self.terms, context);
        let row = held.layer.row();
        let level = held.layer.level();
        let switch = held.switch.take();
        let terms = self.terms.clone();
        Some(self.report(row, level, &terms, switch, run))
    }

    /// Reports a run of the installed layer that panicked: stalled, nothing done.
    ///
    /// `why` is the report's message. `None` while nothing is installed.
    pub fn run_failed(&mut self, why: String) -> Option<Report> {
        let held = self.home.held_mut()?;
        let row = held.layer.row();
        let switch = held.switch.take();
        let terms = self.terms.clone();
        let run = LayerRun {
            stalled: true,
            message: why,
            ..LayerRun::default()
        };
        Some(self.report(row, None, &terms, switch, run))
    }

    /// Keeps the wake `run` raised and what it gave back, and reports it on
    /// `terms`.
    fn report(
        &mut self,
        row: StrategyId,
        level: Option<usize>,
        terms: &Terms,
        switch: Option<Duration>,
        run: LayerRun,
    ) -> Report {
        if let Some(why) = run.wake {
            self.raise(why);
        }
        // A share out of range is held to it; one that is not a number says
        // nothing was done.
        let done = if run.done.is_nan() {
            0.0
        } else {
            run.done.clamp(0.0, 1.0)
        };
        let report = Report {
            agent: self.agent,
            epoch: terms.epoch,
            row,
            measured: run.measured,
            done,
            health: on_time(terms.budget.unwrap_or_default(), &run.measured).min(done),
            over_budget: terms.over_budget,
            stalled: run.stalled,
            // The work the run did, as its lane priced it: the host time its
            // own level quoted on its inputs, in µs.
            workload: level
                .and_then(|level| run.costs.get(level))
                .map(|cost| cost.time.cpu.as_secs_f64() * 1_000_000.0)
                .filter(|us| *us > 0.0),
            switch,
            message: (!run.message.is_empty()).then_some(run.message),
        };
        self.last = LastRun {
            report: Some(report.clone()),
            costs: run.costs,
        };
        report
    }

    /// Returns what the installed layer competes for; nothing while none is.
    pub fn contention(&self) -> Contention {
        self.home
            .held()
            .map_or_else(Contention::none, |held| held.layer.contention())
    }

    /// Shuts down every layer the place holds — installed, staged and kept —
    /// once each.
    pub fn shutdown(&mut self, gpu: &mut GpuSetup<'_>) {
        // A layer out stays out: whoever holds it hands it back.
        if !self.is_out() {
            if let Home::In(mut held) = std::mem::replace(&mut self.home, Home::Empty) {
                held.layer.shutdown(gpu);
            }
        }
        if let Some(mut staged) = self.staged.take() {
            staged.layer.shutdown(gpu);
        }
        for mut kept in self.kept.drain(..) {
            kept.layer.shutdown(gpu);
        }
    }

    /// Keeps `layer` ready for [`KEEP_EPOCHS`] epochs.
    fn keep(&mut self, layer: Box<dyn Layer>) {
        self.kept.push(Kept {
            layer,
            epochs: KEEP_EPOCHS,
        });
    }

    /// Returns whether the installed layer and the kept ones fit `envelope`'s memory
    /// on every device.
    fn memory_fits(&self, envelope: &Envelope) -> bool {
        let held = self
            .home
            .held()
            .into_iter()
            .map(|held| held.layer.memory())
            .chain(self.kept.iter().map(|kept| kept.layer.memory()))
            .fold(PerDevice::<u64>::default(), |sum, memory| PerDevice {
                cpu: sum.cpu.saturating_add(memory.cpu),
                gpu: sum.gpu.saturating_add(memory.gpu),
                npu: sum.npu.saturating_add(memory.npu),
                other: sum.other.saturating_add(memory.other),
            });
        let room = &envelope.memory;
        held.cpu <= room.cpu
            && held.gpu <= room.gpu
            && held.npu <= room.npu
            && held.other <= room.other
    }
}

/// The installed layer of a place, checked out with its terms for one run off the frame.
///
/// The place holds nothing of it meanwhile, so no lock is held across frames;
/// it comes back through [`Place::check_in`].
pub struct CheckedOut {
    held: Held,
    terms: Terms,
}

impl CheckedOut {
    /// Returns the row the layer runs.
    pub fn row(&self) -> StrategyId {
        self.held.layer.row()
    }

    /// Runs the layer once, on the terms it was checked out with.
    pub fn run(&mut self, context: &mut EngineContext<'_>) -> LayerRun {
        self.held.layer.run(&self.terms, context)
    }

    /// Returns what the layer competes for: the permit its run is stamped with.
    pub fn contention(&self) -> Contention {
        self.held.layer.contention()
    }

    /// Returns what the run staged, for the reserve.
    pub fn staged(&mut self) -> crate::lane::Staging {
        self.held.layer.staged()
    }
}

/// Returns how well a run kept to `limit`: the limit over the busiest device's time,
/// at most `1.0`; `1.0` when no time was lent or none was taken.
fn on_time(limit: Duration, measured: &PerDevice<Duration>) -> f32 {
    let took = measured
        .cpu
        .max(measured.gpu)
        .max(measured.npu)
        .max(measured.other);
    if limit.is_zero() || took.is_zero() {
        return 1.0;
    }
    (limit.as_secs_f32() / took.as_secs_f32()).min(1.0)
}
