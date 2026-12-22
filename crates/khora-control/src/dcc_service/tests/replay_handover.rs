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

//! Replacing and stopping a replay while the DCC lends it: each trace starts at
//! its first epoch, and a stopped one lends nothing more.

use super::*;
use khora_core::agent::gorna::DecisionTrace;
use std::time::Instant;

/// How many envelopes each replayed allocation lends.
///
/// Copying them is most of a tick, so a trace filed or stopped at any moment
/// mostly lands while the DCC is lending an epoch.
const ENVELOPES: usize = 2_000;

/// How many times each test replaces or stops a replay, at most.
const HANDOVERS: u32 = 1_000;

/// How long each test goes on replacing or stopping replays: a busy machine
/// makes fewer handovers, never a longer test.
const LASTING: Duration = Duration::from_secs(1);

/// How long a trace may take to be lent before the test gives up on it.
const PATIENCE: Duration = Duration::from_secs(20);

/// Which of a trace's two epochs one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    First,
    Second,
}

/// A replayed epoch, by the trace that holds it and its turn there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Replayed {
    trace: u64,
    turn: Turn,
}

impl Replayed {
    /// Returns the number the epoch carries, its own among every trace's.
    fn epoch(self) -> u64 {
        2 * self.trace + if self.turn == Turn::First { 1 } else { 2 }
    }

    /// Returns the epoch carrying `number`.
    fn numbered(number: u64) -> Self {
        let turn = if number % 2 == 1 {
            Turn::First
        } else {
            Turn::Second
        };
        Self {
            trace: (number - 1) / 2,
            turn,
        }
    }
}

/// A DCC ticking without a pause, and the host's end of its channel.
///
/// It has no agent, so the host takes nothing but replayed allocations; a live
/// one would be passed over.
struct Replays {
    dcc: DccService,
    channel: BudgetChannel,
    /// How many traces were filed; the next one's number.
    filed: u64,
}

impl Replays {
    /// Starts the DCC on a channel of its own.
    fn start() -> Self {
        let (mut dcc, rx) = DccService::new(DccConfig {
            tick_rate: u32::MAX,
            ..DccConfig::default()
        });
        let channel = BudgetChannel::new();
        dcc.connect_budget_channel(channel.clone());
        dcc.start(rx);
        Self {
            dcc,
            channel,
            filed: 0,
        }
    }

    /// Files a trace of two epochs, replacing the one that runs; returns its number.
    fn file(&mut self) -> u64 {
        let trace = self.filed;
        self.filed += 1;
        let agent = AgentId::new("renderer");
        let epochs = [Turn::First, Turn::Second]
            .map(|turn| {
                let epoch = Replayed { trace, turn }.epoch();
                let envelopes = vec![(agent, Envelope::default()); ENVELOPES];
                record(allocation(epoch, Trigger::Refresh, envelopes))
            })
            .into();
        self.dcc.replay_decisions(DecisionTrace { epochs });
        trace
    }

    /// Takes the next replayed epoch waiting on the channel, if any.
    fn take(&self) -> Option<Replayed> {
        while let Some(((_, allocation), in_turn)) = self.channel.take() {
            if in_turn {
                return Some(Replayed::numbered(allocation.epoch.0));
            }
        }
        None
    }

    /// Takes what is lent during `time`, handing each epoch to `seen`.
    fn take_for(&self, time: Duration, mut seen: impl FnMut(Replayed)) {
        let began = Instant::now();
        loop {
            while let Some(lent) = self.take() {
                seen(lent);
            }
            if began.elapsed() >= time {
                return;
            }
            std::hint::spin_loop();
        }
    }

    /// Takes what is lent up to the second epoch of `trace`, handing each
    /// epoch to `seen`; returns how long that took.
    fn take_through(&self, trace: u64, mut seen: impl FnMut(Replayed)) -> Duration {
        let last = Replayed {
            trace,
            turn: Turn::Second,
        };
        let began = Instant::now();
        while began.elapsed() < PATIENCE {
            match self.take() {
                Some(lent) => {
                    seen(lent);
                    if lent == last {
                        return began.elapsed();
                    }
                }
                None => thread::yield_now(),
            }
        }
        panic!(
            "trace {trace}, which nothing replaced, never lent its second epoch ({})",
            last.epoch()
        );
    }
}

/// Returns the handovers to make, numbered, until there were enough or
/// [`LASTING`] has passed.
fn handovers() -> impl Iterator<Item = u32> {
    let began = Instant::now();
    (0..HANDOVERS).take_while(move |_| began.elapsed() < LASTING)
}

/// Takes what waits on `channel`; returns the epochs that waited their turn, in order.
fn in_turn(channel: &BudgetChannel) -> Vec<u64> {
    std::iter::from_fn(|| channel.take())
        .filter(|(_, in_turn)| *in_turn)
        .map(|((_, allocation), _)| allocation.epoch.0)
        .collect()
}

/// Returns the moment of the `n`th handover within the `whole` time a trace takes,
/// spread over it.
fn moment(n: u32, whole: Duration) -> Duration {
    whole * (n % 16) / 16
}

/// **A replay filed while another runs lends its first epoch.**
///
/// A trace is replaced at every moment of its replay, and the one that replaces
/// it is left to run out. Whenever a trace's second epoch is lent, its first
/// was lent just before it.
#[test]
fn a_replay_filed_while_another_runs_lends_its_first_epoch() {
    let mut host = Replays::start();
    let mut before: Option<Replayed> = None;
    let mut starts_at_its_first = |lent: Replayed| {
        let first = Replayed {
            turn: Turn::First,
            ..lent
        };
        assert!(
            lent.turn == Turn::First || before == Some(first),
            "trace {} lent its second epoch ({}) and lost its first ({}); lent before it: {before:?}",
            lent.trace,
            lent.epoch(),
            first.epoch(),
        );
        before = Some(lent);
    };
    let undisturbed = host.file();
    let mut whole = host.take_through(undisturbed, &mut starts_at_its_first);

    for n in handovers() {
        host.file();
        host.take_for(moment(n, whole), &mut starts_at_its_first);
        let replacement = host.file();
        let took = host.take_through(replacement, &mut starts_at_its_first);
        whole = whole.min(took);
    }
}

/// **A stopped replay lends nothing more.**
///
/// A trace is stopped at every moment of its replay. Once the stop returned, no
/// epoch of it reaches the channel: not at once, not while the next trace runs,
/// and not by the time the DCC's thread is over.
#[test]
fn a_stopped_replay_lends_nothing_more() {
    let mut host = Replays::start();
    let undisturbed = host.file();
    let whole = host.take_through(undisturbed, |_| {});
    let extra = |lent: Replayed| -> ! {
        panic!(
            "trace {} was stopped, and its {:?} epoch ({}) was lent after the stop",
            lent.trace,
            lent.turn,
            lent.epoch()
        )
    };

    for n in handovers() {
        let running = host.file();
        host.take_for(moment(n, whole), |lent| {
            if lent.trace != running {
                extra(lent);
            }
        });
        host.dcc.stop_replay();
        if let Some(lent) = host.take() {
            extra(lent);
        }
    }

    host.dcc.stop();
    if let Some(lent) = host.take() {
        extra(lent);
    }
}

/// **A replay filed takes the place of what the running one had left.**
///
/// A trace of two epochs is replaced by one of a single epoch before the DCC
/// starts: only that one is lent. An empty trace leaves nothing to lend.
#[test]
fn a_replay_filed_takes_the_place_of_what_was_left() {
    let trace = |epochs: &[u64]| DecisionTrace {
        epochs: (epochs.iter())
            .map(|&epoch| record(allocation(epoch, Trigger::Refresh, Vec::new())))
            .collect(),
    };
    let (mut dcc, rx) = DccService::new(DccConfig::default());
    let channel = BudgetChannel::new();
    dcc.connect_budget_channel(channel.clone());

    dcc.replay_decisions(trace(&[1, 2]));
    dcc.replay_decisions(trace(&[]));
    assert!(!dcc.is_replaying(), "an empty trace replaces what was left");

    dcc.replay_decisions(trace(&[1, 2]));
    dcc.replay_decisions(trace(&[3]));
    dcc.start(rx);
    let over = wait_for(20, || !dcc.is_replaying());
    dcc.stop();

    assert!(over, "the replay runs out");
    assert_eq!(in_turn(&channel), [3]);
}

/// **A replay filed on a channel just connected is lent whole on it.**
///
/// The DCC is held on its way to lend the next epoch while the host connects a
/// channel, then files a trace of two epochs. Both reach that channel in turn.
#[test]
fn a_replay_filed_after_a_channel_is_connected_is_lent_whole_on_it() {
    /// A multiplier no governor publishes: replaced once a tick has governed.
    const UNGOVERNED: f32 = -1.0;

    let (mut dcc, rx) = DccService::new(DccConfig::default());
    dcc.connect_budget_channel(BudgetChannel::new());
    let context = dcc.context_handle();
    (context.write_recovered()).global_budget_multiplier = UNGOVERNED;
    let registry = Arc::clone(dcc.agent_registry());
    let shared = Arc::clone(&dcc.shared);

    // The first tick governs, then waits for the registry.
    let agents = registry.lock_recovered();
    dcc.start(rx);
    let governed = wait_for(20, || {
        context.read_recovered().global_budget_multiplier != UNGOVERNED
    });
    // Let go, it waits for the replay: time enough to get there. One slower
    // finds the trace filed already, and must lend it whole all the same.
    let mut replay = shared.replay.lock_recovered();
    drop(agents);
    thread::sleep(Duration::from_millis(100));

    let channel = BudgetChannel::new();
    dcc.connect_budget_channel(channel.clone());
    // What `replay_decisions` does, as the one that gets the lock first.
    *replay = [1, 2]
        .map(|epoch| record(allocation(epoch, Trigger::Refresh, Vec::new())))
        .into();
    drop(replay);
    let over = wait_for(20, || !dcc.is_replaying());
    dcc.stop();

    assert!(governed, "the first tick governs");
    assert!(over, "the replay runs out");
    assert_eq!(in_turn(&channel), [1, 2]);
}

/// **A stopped replay is not over until its waiting epochs are withdrawn.**
///
/// The channel is held while the replay is stopped, so the stop waits to
/// withdraw. Until it has, nobody sees the replay over, nor files the next one,
/// whose epochs it would withdraw too.
#[test]
fn a_stopped_replay_is_not_over_until_its_epochs_are_withdrawn() {
    let (mut dcc, _rx) = DccService::new(DccConfig::default());
    let channel = BudgetChannel::new();
    dcc.connect_budget_channel(channel.clone());
    dcc.replay_decisions(DecisionTrace {
        epochs: vec![record(allocation(1, Trigger::Refresh, Vec::new()))],
    });
    let (over_tx, over_rx) = crossbeam_channel::bounded(1);

    let early = thread::scope(|scope| {
        channel.held(|| {
            scope.spawn(|| dcc.stop_replay());
            scope.spawn(|| {
                while dcc.is_replaying() {
                    thread::yield_now();
                }
                let _ = over_tx.send(());
            });
            over_rx.recv_timeout(Duration::from_millis(300)).is_ok()
        })
    });

    assert!(!early, "seen over with its epochs still to withdraw");
    assert!(over_rx.try_recv().is_ok(), "over once they are withdrawn");
}
