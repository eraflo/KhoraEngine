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

//! The agents a round can name without locking them: by their lock, for as long
//! as somebody holds it.

use super::*;
use crate::gorna::known_agents::KnownAgents;

use StrategyId::{Balanced, HighPerformance, LowPower};

const ASH: AgentId = AgentId::new("ash");
const ELM: AgentId = AgentId::new("elm");

/// A lock on an agent of its own.
fn lock() -> Arc<Mutex<dyn Agent>> {
    shared(Bidder::single("ash", 1_000)).1
}

/// **An agent is found by its lock**, with the id and the row it said; another
/// lock finds nothing until it is heard, whatever its agent's name.
#[test]
fn an_agent_is_found_by_its_lock() {
    let (ash, elm, stranger) = (lock(), lock(), lock());
    let mut known = KnownAgents::default();
    assert_eq!(known.find(&ash), None, "none heard");

    known.heard(&ash, ASH, HighPerformance);
    known.heard(&elm, ELM, LowPower);

    assert_eq!(known.find(&ash), Some((ASH, HighPerformance)));
    assert_eq!(known.find(&elm), Some((ELM, LowPower)));
    assert_eq!(known.find(&stranger), None);
}

/// **An agent is found while its lock is held, and forgotten once dropped.**
///
/// Forgetting the gone ones keeps those still held, any holder counting.
#[test]
fn an_agent_is_forgotten_once_its_lock_is_dropped() {
    let (ash, elm) = (lock(), lock());
    let other_holder = Arc::clone(&ash);
    let mut known = KnownAgents::default();
    known.heard(&ash, ASH, HighPerformance);
    known.heard(&elm, ELM, LowPower);

    drop(ash);
    known.forget_gone();
    assert_eq!(known.find(&other_holder), Some((ASH, HighPerformance)));
    assert_eq!(known.agents.len(), 2, "both are held");

    drop(other_holder);
    known.forget_gone();
    assert_eq!(known.find(&elm), Some((ELM, LowPower)));
    assert_eq!(known.agents.len(), 1, "`elm` alone is held");
}

/// **An agent's id and row follow its last offer**, in one entry; another
/// agent's stay.
#[test]
fn an_agents_id_and_row_follow_its_last_offer() {
    let (ash, elm) = (lock(), lock());
    let mut known = KnownAgents::default();
    known.heard(&ash, ASH, LowPower);
    known.heard(&elm, ELM, LowPower);

    known.heard(&ash, ASH, HighPerformance);
    assert_eq!(known.find(&ash), Some((ASH, HighPerformance)));

    let renamed = AgentId::new("oak");
    known.heard(&ash, renamed, Balanced);
    assert_eq!(known.find(&ash), Some((renamed, Balanced)));
    assert_eq!(known.find(&elm), Some((ELM, LowPower)));
    assert_eq!(known.agents.len(), 2, "one entry per lock");
}

/// **A round forgets the agents nobody holds any more**, and keeps the others.
#[test]
fn a_round_forgets_the_agents_nobody_holds() {
    let (ash, elm) = (lock(), shared(Bidder::single("elm", 1_000)).1);
    let mut arbitrator = arbitrator();
    let ask = Ask::of(16.0, Trigger::Refresh);
    ask.run(&mut arbitrator, &[ash, Arc::clone(&elm)]);
    assert_eq!(arbitrator.known.agents.len(), 2);

    ask.run(&mut arbitrator, &[]);

    assert_eq!(arbitrator.known.agents.len(), 1, "`ash` was dropped");
    assert_eq!(arbitrator.known.find(&elm), Some((ELM, LowPower)));
}
