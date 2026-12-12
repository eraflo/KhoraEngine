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

//! A family's kinds of work, added by registration: a `#[works]` field
//! declares, fetches, runs and gives back every kind registered for its
//! family, in the order their `after` gives, and a refusal anywhere in the
//! fetch gives back every request taken before it.

use std::any::TypeId;
use std::collections::BTreeSet;

use khora_core::agent::registration::{check_registrations, AgentRegistration, BootError};
use khora_core::agent::{AgentImportance, ExecutionPhase};
use khora_core::event::{Channel, Cursor, WhenFull};
use khora_core::gpu::{DeviceCaps, GpuSetup};
use khora_core::lane::erased::{AnyLane, Erased, RunOutcome};
use khora_core::lane::family::LaneFamily;
use khora_core::lane::guard::{InputRefusal, Reason, SinkKind, SourceKind};
use khora_core::lane::io::{Declaration, FrameId, InputSource, LaneInputs, OutputSink};
use khora_core::lane::work::WorkRegistration;
use khora_core::lane::{LaneBus, OutputDeck, Reserve, Staging};
use khora_core::Runtime;

use crate::bakery::{OnlyOrders, Order, TakesOrders};
use crate::chores::{
    Broom, Bucket, ChoreFamily, ChoreInputs, ChoreLane, Doing, Errand, IdleInputs, Mop, Mopped,
    Sweep, Swept, WorksThenUnheld, CHORES, CYCLIC, MOP_COST, ORDERED, SWEEP_COST,
};

/// The chores filed on a runtime, and their channels.
struct Filed {
    runtime: Runtime,
    sweeps: Channel<Sweep>,
    mops: Channel<Mop>,
}

impl Filed {
    /// A runtime holding `sweeps` and `mops` filed, a broom of reach 10 and,
    /// when `bucket`, a bucket of 2 litres.
    fn new(sweeps: &[u32], mops: &[u32], bucket: bool) -> Self {
        let sweep_channel = Channel::<Sweep>::bounded(8, WhenFull::Reject);
        for room in sweeps {
            sweep_channel.send(Sweep(*room));
        }
        let mop_channel = Channel::<Mop>::bounded(8, WhenFull::Reject);
        for room in mops {
            mop_channel.send(Mop(*room));
        }
        let mut runtime = Runtime::new();
        runtime.resources.insert(sweep_channel.clone());
        runtime.resources.insert(mop_channel.clone());
        runtime.resources.insert(Broom { reach: 10 });
        if bucket {
            runtime.resources.insert(Bucket { litres: 2 });
        }
        Self {
            runtime,
            sweeps: sweep_channel,
            mops: mop_channel,
        }
    }

    /// The sweeps still waiting, read without taking.
    fn waiting_sweeps(&self) -> Vec<Sweep> {
        self.sweeps.read(&mut Cursor::default())
    }

    /// The mops still waiting, read without taking.
    fn waiting_mops(&self) -> Vec<Mop> {
        self.mops.read(&mut Cursor::default())
    }
}

/// Runs `lane` once over `filed` as the background runs it: returns how the
/// run ended and what it staged.
fn run(lane: &mut dyn AnyLane, filed: &Filed) -> (RunOutcome, Staging) {
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);
    let mut deck = OutputDeck::new();
    let mut staging = Staging::new();
    let outcome = {
        let mut sink = OutputSink::new(&mut deck).with_staging(&mut staging);
        lane.run(0, &mut source, &mut sink, &mut GpuSetup::headless())
            .outcome
    };
    (outcome, staging)
}

/// Returns the names of the kinds registered for `family`, in order.
fn names_in_order(family: khora_core::agent::gorna::AgentId) -> Vec<&'static str> {
    WorkRegistration::in_order(family)
        .iter()
        .map(|registration| registration.name)
        .collect()
}

/// **A family declares every registered kind's inputs and outputs.** The
/// chores lane names no kind, yet its declaration takes both kinds' channels,
/// reads both kinds' resources and stages both kinds' results — and nothing of
/// a kind registered for another family. Its contention follows: the channels
/// locked, the resources read, no deck slot.
#[test]
fn a_family_declares_every_registered_works_inputs_and_outputs() {
    let declaration = Erased::new(ChoreLane::default()).declaration();

    let inputs: BTreeSet<(SourceKind, TypeId)> = declaration
        .inputs()
        .iter()
        .map(|input| (input.kind, input.ty))
        .collect();
    for expected in [
        (SourceKind::Take, TypeId::of::<Channel<Sweep>>()),
        (SourceKind::Resource, TypeId::of::<Broom>()),
        (SourceKind::Take, TypeId::of::<Channel<Mop>>()),
        (SourceKind::Resource, TypeId::of::<Bucket>()),
    ] {
        assert!(
            inputs.contains(&expected),
            "every kind's input is declared: {:?}",
            declaration.inputs()
        );
    }
    assert!(
        !inputs.contains(&(SourceKind::Take, TypeId::of::<Channel<Errand>>())),
        "another family's kind is not the chores family's: {:?}",
        declaration.inputs()
    );

    let outputs: BTreeSet<(SinkKind, TypeId)> = declaration
        .outputs()
        .iter()
        .map(|output| (output.kind, output.ty))
        .collect();
    assert_eq!(
        outputs,
        BTreeSet::from([
            (SinkKind::Staged, TypeId::of::<Swept>()),
            (SinkKind::Staged, TypeId::of::<Mopped>()),
        ]),
        "every kind's result is staged"
    );

    let contention = declaration.contention();
    assert_eq!(
        contention.writes.iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([TypeId::of::<Channel<Sweep>>(), TypeId::of::<Channel<Mop>>()]),
        "each kind's channel is locked"
    );
    assert_eq!(
        contention.reads.iter().copied().collect::<BTreeSet<_>>(),
        BTreeSet::from([TypeId::of::<Broom>(), TypeId::of::<Bucket>()]),
        "each kind's resource is read"
    );
    assert!(
        contention.deck.is_empty(),
        "a staged result writes no deck slot: {:?}",
        contention.deck
    );
}

/// Returns the chores family's registration, at the background, its one lane
/// the chores lane.
fn chores_at_the_background() -> AgentRegistration {
    AgentRegistration {
        family: TypeId::of::<ChoreFamily>(),
        family_name: ChoreFamily::NAME,
        agent: ChoreFamily::AGENT,
        semantics: ChoreFamily::SEMANTICS,
        phase: ExecutionPhase::BACKGROUND,
        importance: AgentImportance::Optional,
        after: &[],
        fixed_step: None,
        default_level: None,
        module: module_path!(),
        lanes: &[|| -> Box<dyn AnyLane> { Box::new(Erased::new(ChoreLane::default())) }],
    }
}

/// **A background family whose works take their mailboxes boots.** Each
/// kind's channel has a `Take` mailbox of the chores family, each kind's
/// resource is held by the runtime, every input is a take or a resource, and
/// every output is staged.
#[test]
fn a_background_family_whose_works_take_their_mailboxes_boots() {
    let filed = Filed::new(&[], &[], true);

    assert_eq!(
        check_registrations(
            &[&chores_at_the_background()],
            &filed.runtime,
            &DeviceCaps::default()
        ),
        Ok(())
    );
}

/// **Boot refuses a family whose kind reads a resource the runtime does not
/// hold**, naming the kind's own field: the mop kind's bucket.
#[test]
fn boot_refuses_a_kind_whose_resource_the_runtime_does_not_hold() {
    let filed = Filed::new(&[], &[], false);

    match check_registrations(
        &[&chores_at_the_background()],
        &filed.runtime,
        &DeviceCaps::default(),
    ) {
        Err(BootError::UnknownResource {
            family,
            lane,
            field,
            resource,
        }) => {
            assert_eq!(family, "chores");
            assert!(lane.ends_with("ChoreLane"), "the lane is named: {lane}");
            assert_eq!(field, "bucket");
            assert!(
                resource.ends_with("Bucket"),
                "the resource is named: {resource}"
            );
        }
        other => panic!("expected UnknownResource, got {other:?}"),
    }
}

/// **Works run in the order their `after` gives.** `mop` names `sweep` in
/// its `after`, so it comes second though its name comes first; in the
/// ordered family, `a` comes after `c`, and `b` and `c`, free to go in either
/// order, go by name.
#[test]
fn works_run_in_the_order_their_after_gives() {
    assert_eq!(names_in_order(CHORES), vec!["sweep", "mop"]);
    assert_eq!(names_in_order(ORDERED), vec!["b", "c", "a"]);
}

/// **A cycle of `after` falls back to name order.** `x` comes after `y` and
/// `y` after `x`: no order satisfies both, and neither kind is dropped.
#[test]
fn a_cycle_of_after_falls_back_to_name_order() {
    assert_eq!(names_in_order(CYCLIC), vec!["w", "x", "y"]);
}

/// **Works price each kind's units, kinds in order.** Three sweeps and two
/// mops wait: the first list is the sweeps', the second the mops'.
#[test]
fn works_price_each_kinds_units_in_kind_order() {
    let filed = Filed::new(&[1, 2, 3], &[4, 5], true);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);

    let inputs = ChoreInputs::fetch(&mut source).expect("every kind's inputs are held");

    assert_eq!(
        inputs.works.units(),
        vec![vec![SWEEP_COST; 3], vec![MOP_COST; 2]]
    );
}

/// **A family no kind is registered for has no units**, and its works fetch
/// from a runtime holding nothing.
#[test]
fn a_family_with_no_registered_work_has_no_units() {
    let runtime = Runtime::new();
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &runtime);

    let inputs = IdleInputs::fetch(&mut source).expect("no kind, nothing to refuse");

    assert!(inputs.works.units().is_empty());
}

/// **A refused field after the works gives back what the works took.** Both
/// kinds take their requests, then the field after them is refused: the lane
/// never saw the requests, so both channels hold them still, in order.
#[test]
fn a_refused_kind_input_gives_back_what_earlier_fields_took() {
    let filed = Filed::new(&[1, 2], &[3], true);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);

    let refused = WorksThenUnheld::fetch(&mut source).map(|_| ());

    assert_eq!(
        refused,
        Err(InputRefusal {
            field: "unheld",
            source: SourceKind::Resource,
            reason: Reason::Missing,
        })
    );
    assert_eq!(filed.waiting_sweeps(), vec![Sweep(1), Sweep(2)]);
    assert_eq!(filed.waiting_mops(), vec![Mop(3)]);
}

/// **A refusal inside a later kind gives back what earlier kinds took.**
/// The sweeps are taken, the mops are taken, then the bucket is refused: the
/// refusal names the mop kind's field, and both channels hold their requests.
#[test]
fn a_refusal_inside_a_later_kind_gives_back_what_earlier_kinds_took() {
    let filed = Filed::new(&[1, 2], &[3], false);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);

    let refused = ChoreInputs::fetch(&mut source).map(|_| ());

    assert_eq!(
        refused,
        Err(InputRefusal {
            field: "bucket",
            source: SourceKind::Resource,
            reason: Reason::Missing,
        })
    );
    assert_eq!(filed.waiting_sweeps(), vec![Sweep(1), Sweep(2)]);
    assert_eq!(filed.waiting_mops(), vec![Mop(3)]);
}

/// A runtime whose order channel holds `orders`, and that channel.
fn orders_filed(orders: &[u32]) -> (Runtime, Channel<Order>) {
    let channel = Channel::<Order>::bounded(8, WhenFull::Reject);
    for order in orders {
        channel.send(Order(*order));
    }
    let mut runtime = Runtime::new();
    runtime.resources.insert(channel.clone());
    (runtime, channel)
}

/// **A nested fetch keeps none of its takes.** Fetched as the fields of an
/// outer input, the orders are taken but left for the outer fetch: restoring
/// the takes puts them back.
#[test]
fn fetch_fields_leaves_its_takes_to_the_outer_fetch() {
    let (runtime, channel) = orders_filed(&[1, 2]);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &runtime);

    let inputs = OnlyOrders::fetch_fields(&mut source).expect("the channel is held");
    assert_eq!(inputs.orders, vec![Order(1), Order(2)]);
    assert!(channel.is_empty(), "the premise: the orders were taken");

    source.restore_takes();

    assert_eq!(
        channel.read(&mut Cursor::default()),
        vec![Order(1), Order(2)],
        "the nested fetch left its takes to restore"
    );
}

/// **A refused nested fetch restores none of its takes itself.** The orders
/// are taken, then the settings are refused: the orders wait for the outer
/// fetch to restore them, which puts them back in order.
#[test]
fn fetch_fields_refused_leaves_its_takes_to_the_outer_fetch() {
    let (runtime, channel) = orders_filed(&[1, 2]);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &runtime);

    let refused = TakesOrders::fetch_fields(&mut source).map(|_| ());
    assert_eq!(
        refused,
        Err(InputRefusal {
            field: "settings",
            source: SourceKind::Resource,
            reason: Reason::Missing,
        })
    );
    assert!(
        channel.is_empty(),
        "the nested fetch restores nothing itself"
    );

    source.restore_takes();

    assert_eq!(
        channel.read(&mut Cursor::default()),
        vec![Order(1), Order(2)]
    );
}

/// **What a run leaves in a kind goes back to its mailbox.** The lane does
/// the first unit of each kind: the sweeps and mops it left are back on their
/// channels, in order, and only what it did is staged.
#[test]
fn what_a_run_leaves_in_a_kind_goes_back_to_its_mailbox() {
    let filed = Filed::new(&[1, 2, 3], &[4, 5], true);
    let mut lane = Erased::new(ChoreLane {
        doing: Doing::TheFirstOfEach,
    });

    let (outcome, staging) = run(&mut lane, &filed);

    assert!(
        matches!(outcome, RunOutcome::Recorded(_)),
        "the run records: {outcome:?}"
    );
    assert_eq!(filed.waiting_sweeps(), vec![Sweep(2), Sweep(3)]);
    assert_eq!(filed.waiting_mops(), vec![Mop(5)]);
    let reserve = Reserve::new();
    reserve.receive(staging);
    assert_eq!(reserve.take::<Swept>(), vec![Swept(10)]);
    assert_eq!(reserve.take::<Mopped>(), vec![Mopped(8)]);
}

/// **Works give back what each kind still holds.** Fetched, then given back
/// untouched: every sweep and every mop is back on its channel, in order.
#[test]
fn works_give_back_what_each_kind_still_holds() {
    let filed = Filed::new(&[1, 2], &[3], true);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);
    let inputs = ChoreInputs::fetch(&mut source).expect("every kind's inputs are held");
    assert!(
        filed.sweeps.is_empty() && filed.mops.is_empty(),
        "the premise: the fetch took every request"
    );

    inputs.works.give_back(&mut source);

    assert_eq!(filed.waiting_sweeps(), vec![Sweep(1), Sweep(2)]);
    assert_eq!(filed.waiting_mops(), vec![Mop(3)]);
}

/// **A kind added by registration runs without touching the family.** The
/// chores lane names no kind; run over two sweeps and a mop, it stages what
/// each kind made with its own resource, and leaves both channels empty.
#[test]
fn a_kind_added_by_registration_runs_without_touching_the_family() {
    let filed = Filed::new(&[1, 2], &[3], true);
    let mut lane = Erased::new(ChoreLane::default());

    let (outcome, staging) = run(&mut lane, &filed);

    assert!(
        matches!(outcome, RunOutcome::Recorded(_)),
        "the run records: {outcome:?}"
    );
    let reserve = Reserve::new();
    reserve.receive(staging);
    assert_eq!(reserve.take::<Swept>(), vec![Swept(10), Swept(20)]);
    assert_eq!(reserve.take::<Mopped>(), vec![Mopped(6)]);
    assert!(filed.sweeps.is_empty(), "every sweep was done");
    assert!(filed.mops.is_empty(), "every mop was done");
}

/// **A quote prices every kind's units and takes nothing.** The chores lane's
/// cost is the sum of every unit waiting, and the channels hold what they
/// held.
#[test]
fn a_quote_prices_every_kinds_units_and_takes_nothing() {
    let filed = Filed::new(&[1, 2, 3], &[4, 5], true);
    let lane = Erased::new(ChoreLane::default());
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);

    let costs = lane.quote(&mut source).expect("the lane is quoted");

    assert_eq!(costs.len(), 1, "one level: {costs:?}");
    assert_eq!(costs[0].time.cpu, SWEEP_COST * 3 + MOP_COST * 2);
    assert_eq!(filed.waiting_sweeps(), vec![Sweep(1), Sweep(2), Sweep(3)]);
    assert_eq!(filed.waiting_mops(), vec![Mop(4), Mop(5)]);
}

/// **Declaring the works declares what fetching them touches.** The fetch
/// of the chores inputs reaches exactly what their declaration names.
#[test]
fn fetching_the_works_touches_what_they_declare() {
    let filed = Filed::new(&[1], &[2], true);
    let bus = LaneBus::new();
    let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);

    ChoreInputs::fetch(&mut source).expect("every kind's inputs are held");

    let mut declared = Declaration::default();
    ChoreInputs::declare(&mut declared);
    let touched: BTreeSet<_> = source
        .touched()
        .inputs()
        .iter()
        .map(|input| (input.kind, input.ty))
        .collect();
    let named: BTreeSet<_> = declared
        .inputs()
        .iter()
        .map(|input| (input.kind, input.ty))
        .collect();
    assert_eq!(touched, named);
}

/// Returns every position a kind named `name` holds in `order`.
fn positions_of(order: &[&str], name: &str) -> Vec<usize> {
    order
        .iter()
        .enumerate()
        .filter(|(_, kind)| **kind == name)
        .map(|(index, _)| index)
        .collect()
}

/// **A kind in no cycle still comes after what its `after` names.** `m` and
/// `n` name each other, so they go by name; `a` is in no cycle and names `n`,
/// so it comes after `n` though its name comes first.
#[test]
fn a_kind_after_a_cycle_member_still_comes_after_it() {
    let order = names_in_order(crate::chores::PAST_A_CYCLE);

    assert_eq!(order.len(), 3, "no kind is dropped: {order:?}");
    assert!(
        positions_of(&order, "a") > positions_of(&order, "n"),
        "`a` names `n` in its `after` and is in no cycle: {order:?}"
    );
}

/// **An `after` naming a kind of another family is met.** `a` names the
/// chores family's `sweep`: it waits for nothing, so it goes first by name.
#[test]
fn an_after_naming_another_familys_kind_is_met() {
    assert_eq!(names_in_order(crate::chores::FOREIGN_AFTER), vec!["a", "b"]);
}

/// **A kind comes after every kind of the name its `after` gives.** Two
/// kinds are named `d`, one of them after `z`: `f` names `d`, so it comes
/// after both.
#[test]
fn a_kind_comes_after_every_kind_of_the_name_it_names() {
    let order = names_in_order(crate::chores::SHARED_NAME);

    assert_eq!(order.len(), 4, "no kind is dropped: {order:?}");
    let last_d = positions_of(&order, "d").into_iter().max();
    assert!(
        positions_of(&order, "f").into_iter().min() > last_d,
        "`f` comes after every kind named `d`: {order:?}"
    );
}

/// **Works do only the kinds the counts reach.** With one count for two
/// kinds, the first sweep is done and every mop waits; counts past the last
/// kind are not read. What is left goes back to its channel, in order.
#[test]
fn works_do_only_the_kinds_the_counts_reach() {
    use khora_core::lane::io::LaneOutputs;

    for (counts, swept, sweeps_left, mopped, mops_left) in [
        (
            &[1][..],
            vec![Swept(10)],
            vec![Sweep(2)],
            vec![],
            vec![Mop(3)],
        ),
        (
            &[1, 1, 7][..],
            vec![Swept(10)],
            vec![Sweep(2)],
            vec![Mopped(6)],
            vec![],
        ),
    ] {
        let filed = Filed::new(&[1, 2], &[3], true);
        let bus = LaneBus::new();
        let mut source = InputSource::new(FrameId(0), &bus, &filed.runtime);
        let mut inputs = ChoreInputs::fetch(&mut source).expect("every kind's inputs are held");
        let mut deck = OutputDeck::new();
        let mut staging = Staging::new();
        {
            let mut sink = OutputSink::new(&mut deck).with_staging(&mut staging);
            let mut outputs =
                crate::chores::ChoreOutputs::open(&mut sink).expect("staged outputs open");
            inputs.works.run(counts, &mut outputs.works);
            outputs.commit(&mut sink).expect("a staging is lent");
        }
        inputs.works.give_back(&mut source);

        let reserve = Reserve::new();
        reserve.receive(staging);
        assert_eq!(reserve.take::<Swept>(), swept, "counts {counts:?}");
        assert_eq!(reserve.take::<Mopped>(), mopped, "counts {counts:?}");
        assert_eq!(filed.waiting_sweeps(), sweeps_left, "counts {counts:?}");
        assert_eq!(filed.waiting_mops(), mops_left, "counts {counts:?}");
    }
}
