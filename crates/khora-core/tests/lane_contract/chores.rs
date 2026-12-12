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

//! What the work tests share: a family whose kinds of work, sweeping and
//! mopping, are added by registration alone; its one lane, which names no
//! kind; and families only the order of their kinds is read from.

use std::time::Duration;

use khora_core::agent::gorna::{AgentId, StrategyId};
use khora_core::event::{BetweenSessions, Mailbox, Reader, Supersedes};
use khora_core::lane::cost::{Cost, PerDevice};
use khora_core::lane::family::{LaneFamily, Semantics};
use khora_core::lane::level::Level;
use khora_core::lane::work::{Work, WorkOutputs, Works};
use khora_core::lane::{Lane, LaneError, LaneReport, Staged};
use khora_macros::{LaneInputs, LaneOutputs};

use crate::fixtures::level;

/// The chores family's agent: the family the sweep and mop kinds name.
pub const CHORES: AgentId = AgentId::new("chores");

/// A family whose kinds are registered out of name order.
pub const ORDERED: AgentId = AgentId::new("ordered_chores");

/// A family whose kinds name each other in their `after`.
pub const CYCLIC: AgentId = AgentId::new("cyclic_chores");

/// A family no kind of work is registered for.
pub const IDLE: AgentId = AgentId::new("idle_chores");

/// What one sweep is priced at.
pub const SWEEP_COST: Duration = Duration::from_millis(3);

/// What one mop is priced at.
pub const MOP_COST: Duration = Duration::from_millis(5);

// ─── Requests ───────────────────────────────────────────────────────────────

/// A request to sweep one room.
#[derive(Debug, Clone, PartialEq)]
pub struct Sweep(pub u32);
impl Supersedes for Sweep {}

/// A request to mop one room.
#[derive(Debug, Clone, PartialEq)]
pub struct Mop(pub u32);
impl Supersedes for Mop {}

/// A request a kind of another family takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Errand(pub u32);
impl Supersedes for Errand {}

inventory::submit! {
    Mailbox::of::<Sweep>(CHORES, Reader::Take, BetweenSessions::Hold)
}
inventory::submit! {
    Mailbox::of::<Mop>(CHORES, Reader::Take, BetweenSessions::Hold)
}
inventory::submit! {
    Mailbox::of::<Errand>(ORDERED, Reader::Take, BetweenSessions::Hold)
}

// ─── Resources ──────────────────────────────────────────────────────────────

/// What sweeping reads: each room swept counts `reach` times its number.
#[derive(Debug)]
pub struct Broom {
    pub reach: u32,
}

/// What mopping reads: each room mopped counts `litres` times its number.
#[derive(Debug)]
pub struct Bucket {
    pub litres: u32,
}

/// A resource no runtime of these tests holds.
#[derive(Debug)]
pub struct Unheld;

// ─── Staged results ─────────────────────────────────────────────────────────

/// What sweeping one room stages.
#[derive(Debug, Clone, PartialEq)]
pub struct Swept(pub u32);
impl Supersedes for Swept {}
impl Staged for Swept {}

/// What mopping one room stages.
#[derive(Debug, Clone, PartialEq)]
pub struct Mopped(pub u32);
impl Supersedes for Mopped {}
impl Staged for Mopped {}

// ─── Kinds of work of the chores family ─────────────────────────────────────

/// What sweeping reads: the rooms filed, then the broom.
#[derive(LaneInputs)]
pub struct SweepInputs<'f> {
    #[take]
    pub sweeps: Vec<Sweep>,
    #[resource]
    pub broom: &'f Broom,
}

/// What sweeping stages.
#[derive(LaneOutputs, Default)]
pub struct SweepOutputs {
    #[staged]
    pub swept: Vec<Swept>,
}

/// Sweeps each room filed, one unit per room.
pub struct SweepWork;

impl Work for SweepWork {
    type Family = ChoreFamily;
    const NAME: &'static str = "sweep";
    const AFTER: &'static [&'static str] = &[];
    type Inputs<'f> = SweepInputs<'f>;
    type Outputs = SweepOutputs;

    fn units(inputs: &SweepInputs<'_>) -> Vec<Duration> {
        vec![SWEEP_COST; inputs.sweeps.len()]
    }

    fn run(count: usize, inputs: &mut SweepInputs<'_>, outputs: &mut SweepOutputs) {
        for sweep in inputs.sweeps.drain(..count) {
            outputs.swept.push(Swept(sweep.0 * inputs.broom.reach));
        }
    }
}

khora_core::register_work!(SweepWork);

/// What mopping reads: the rooms filed, then the bucket.
#[derive(LaneInputs)]
pub struct MopInputs<'f> {
    #[take]
    pub mops: Vec<Mop>,
    #[resource]
    pub bucket: &'f Bucket,
}

/// What mopping stages.
#[derive(LaneOutputs, Default)]
pub struct MopOutputs {
    #[staged]
    pub mopped: Vec<Mopped>,
}

/// Mops each room filed, one unit per room, after the sweeping: its name
/// comes first, its `after` puts it second.
pub struct MopWork;

impl Work for MopWork {
    type Family = ChoreFamily;
    const NAME: &'static str = "mop";
    const AFTER: &'static [&'static str] = &["sweep"];
    type Inputs<'f> = MopInputs<'f>;
    type Outputs = MopOutputs;

    fn units(inputs: &MopInputs<'_>) -> Vec<Duration> {
        vec![MOP_COST; inputs.mops.len()]
    }

    fn run(count: usize, inputs: &mut MopInputs<'_>, outputs: &mut MopOutputs) {
        for mop in inputs.mops.drain(..count) {
            outputs.mopped.push(Mopped(mop.0 * inputs.bucket.litres));
        }
    }
}

khora_core::register_work!(MopWork);

// ─── The chores family and its lane ─────────────────────────────────────────

/// The chores family's outputs: whatever its registered kinds stage.
#[derive(LaneOutputs)]
pub struct ChoreOutputs {
    #[works]
    pub works: WorkOutputs<ChoreFamily>,
}

/// A family that names none of its kinds of work.
pub struct ChoreFamily;

impl LaneFamily for ChoreFamily {
    const NAME: &'static str = "chores";
    const AGENT: AgentId = CHORES;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = ChoreOutputs;
}

/// What the chores lane reads: its registered kinds' inputs.
#[derive(LaneInputs)]
pub struct ChoreInputs<'f> {
    #[works]
    pub works: Works<'f, ChoreFamily>,
}

/// The registered kinds' inputs, then a resource no runtime holds.
#[derive(LaneInputs)]
#[allow(dead_code)]
pub struct WorksThenUnheld<'f> {
    #[works]
    pub works: Works<'f, ChoreFamily>,
    #[resource]
    pub unheld: &'f Unheld,
}

/// How many units of each kind the chores lane does in one run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Doing {
    /// Every unit waiting.
    #[default]
    Everything,
    /// The first unit of each kind; the rest waits.
    TheFirstOfEach,
}

const LEVELS: &[Level] = &[level(StrategyId::Balanced, "chores")];

/// The chores family's one lane: it prices and does units without knowing
/// which kinds there are.
#[derive(Debug, Default)]
pub struct ChoreLane {
    pub doing: Doing,
}

impl Lane for ChoreLane {
    type Family = ChoreFamily;
    type Inputs<'f> = ChoreInputs<'f>;

    fn levels(&self) -> &[Level] {
        LEVELS
    }

    fn cost(&self, _level: usize, inputs: &ChoreInputs<'_>) -> Cost {
        let time = inputs.works.units().iter().flatten().sum();
        Cost {
            time: PerDevice {
                cpu: time,
                ..PerDevice::default()
            },
            ..Cost::default()
        }
    }

    fn record(
        &mut self,
        _level: usize,
        inputs: &mut ChoreInputs<'_>,
        out: &mut ChoreOutputs,
    ) -> Result<LaneReport, LaneError> {
        let counts: Vec<usize> = inputs
            .works
            .units()
            .iter()
            .map(|units| match self.doing {
                Doing::Everything => units.len(),
                Doing::TheFirstOfEach => units.len().min(1),
            })
            .collect();
        inputs.works.run(&counts, &mut out.works);
        Ok(LaneReport {
            done: 1.0,
            stalled: false,
            message: None,
        })
    }
}

// ─── Families only the order of their kinds is read from ────────────────────

/// Reads nothing.
#[derive(LaneInputs)]
pub struct NoRequests {}

/// Stages nothing.
#[derive(LaneOutputs, Default)]
pub struct NoResults {}

/// A family whose kinds go out of name order.
pub struct OrderedFamily;

impl LaneFamily for OrderedFamily {
    const NAME: &'static str = "ordered_chores";
    const AGENT: AgentId = ORDERED;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = NoResults;
}

/// A family whose kinds name each other in their `after`.
pub struct CyclicFamily;

impl LaneFamily for CyclicFamily {
    const NAME: &'static str = "cyclic_chores";
    const AGENT: AgentId = CYCLIC;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = NoResults;
}

/// A family with no kind of work.
pub struct IdleFamily;

impl LaneFamily for IdleFamily {
    const NAME: &'static str = "idle_chores";
    const AGENT: AgentId = IDLE;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = NoResults;
}

/// The works of the family no kind is registered for.
#[derive(LaneInputs)]
pub struct IdleInputs<'f> {
    #[works]
    pub works: Works<'f, IdleFamily>,
}

/// A kind of work of `$family` named `$name`, done after `$after`, that reads
/// and stages nothing.
macro_rules! named_work {
    ($work:ident, $family:ty, $name:literal, [$($after:literal),*]) => {
        pub struct $work;

        impl Work for $work {
            type Family = $family;
            const NAME: &'static str = $name;
            const AFTER: &'static [&'static str] = &[$($after),*];
            type Inputs<'f> = NoRequests;
            type Outputs = NoResults;

            fn units(_inputs: &NoRequests) -> Vec<Duration> {
                Vec::new()
            }

            fn run(_count: usize, _inputs: &mut NoRequests, _outputs: &mut NoResults) {}
        }

        khora_core::register_work!($work);
    };
}

named_work!(OrderedA, OrderedFamily, "a", ["c"]);
named_work!(OrderedC, OrderedFamily, "c", []);
named_work!(CyclicW, CyclicFamily, "w", []);
named_work!(CyclicX, CyclicFamily, "x", ["y"]);
named_work!(CyclicY, CyclicFamily, "y", ["x"]);

/// What the errand kind reads: the errands filed.
#[derive(LaneInputs)]
pub struct ErrandInputs {
    #[take]
    pub errands: Vec<Errand>,
}

/// The ordered family's kind named `b`, which takes errands: a channel no
/// kind of the chores family takes.
pub struct ErrandWork;

impl Work for ErrandWork {
    type Family = OrderedFamily;
    const NAME: &'static str = "b";
    const AFTER: &'static [&'static str] = &[];
    type Inputs<'f> = ErrandInputs;
    type Outputs = NoResults;

    fn units(inputs: &ErrandInputs) -> Vec<Duration> {
        vec![Duration::from_millis(1); inputs.errands.len()]
    }

    fn run(count: usize, inputs: &mut ErrandInputs, _outputs: &mut NoResults) {
        inputs.errands.drain(..count);
    }
}

khora_core::register_work!(ErrandWork);

// ─── Families whose `after` reach past a cycle, a family or a shared name ───

/// A family whose kinds `m` and `n` name each other, and whose kind `a`,
/// in no cycle, comes after `n`.
pub const PAST_A_CYCLE: AgentId = AgentId::new("chores_past_a_cycle");

/// A family whose kind `a` names a kind of the chores family in its `after`.
pub const FOREIGN_AFTER: AgentId = AgentId::new("chores_foreign_after");

/// A family two of whose kinds share the name `d`, and whose kind `f` comes after `d`.
pub const SHARED_NAME: AgentId = AgentId::new("chores_shared_name");

/// The family of [`PAST_A_CYCLE`].
pub struct PastACycleFamily;

impl LaneFamily for PastACycleFamily {
    const NAME: &'static str = "chores_past_a_cycle";
    const AGENT: AgentId = PAST_A_CYCLE;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = NoResults;
}

/// The family of [`FOREIGN_AFTER`].
pub struct ForeignAfterFamily;

impl LaneFamily for ForeignAfterFamily {
    const NAME: &'static str = "chores_foreign_after";
    const AGENT: AgentId = FOREIGN_AFTER;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = NoResults;
}

/// The family of [`SHARED_NAME`].
pub struct SharedNameFamily;

impl LaneFamily for SharedNameFamily {
    const NAME: &'static str = "chores_shared_name";
    const AGENT: AgentId = SHARED_NAME;
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = NoResults;
}

named_work!(PastACycleA, PastACycleFamily, "a", ["n"]);
named_work!(PastACycleM, PastACycleFamily, "m", ["n"]);
named_work!(PastACycleN, PastACycleFamily, "n", ["m"]);
named_work!(ForeignA, ForeignAfterFamily, "a", ["sweep"]);
named_work!(ForeignB, ForeignAfterFamily, "b", []);
named_work!(SharedLate, SharedNameFamily, "d", ["z"]);
named_work!(SharedEarly, SharedNameFamily, "d", []);
named_work!(SharedAfter, SharedNameFamily, "f", ["d"]);
named_work!(SharedZ, SharedNameFamily, "z", []);
