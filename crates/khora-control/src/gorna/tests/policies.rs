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

//! The developer's rules as a round reads them: what an agent given none runs,
//! which rules make two policies differ, and how the journal lists them.

use super::*;

const ASH: AgentId = AgentId::new("ash");
const ELM: AgentId = AgentId::new("elm");
const OAK: AgentId = AgentId::new("oak");

/// A hint capping `agent` at `max_ms`.
fn cap(agent: AgentId, max_ms: f32) -> EngineHint {
    EngineHint::Cap { agent, max_ms }
}

/// A hint weighing `agent` at `weight`.
fn prioritize(agent: AgentId, weight: f32) -> EngineHint {
    EngineHint::Prioritize { agent, weight }
}

/// **An agent without a rule runs the default ones**, beside one that has some.
#[test]
fn policies_give_an_agent_without_one_the_default() {
    let mut policies = Policies::default();
    policies.set_mode(ASH, AdaptationMode::Stable);
    policies.hint(cap(ASH, 5.0));

    assert_eq!(policies.mode(ASH), AdaptationMode::Stable);
    assert_eq!(policies.hints(ASH).cap_ms, Some(5.0));
    assert_eq!(policies.mode(ELM), AdaptationMode::Learning);
    assert_eq!(policies.hints(ELM), AgentHints::default());
}

/// **Policies differ only by their effective rules.**
///
/// The default mode set by name, or the hints of an agent cleared, give the
/// effective policies of none at all. Any other mode or hint gives others, and
/// so does the same rule under another value or on another agent.
#[test]
fn policies_differ_only_by_their_effective_rules() {
    let none = Policies::default().effective();

    let mut policies = Policies::default();
    policies.set_mode(ASH, AdaptationMode::Learning);
    policies.clear_hints(ELM);
    assert_eq!(policies.effective(), none, "the default mode, no hint");

    let stable = under_mode("ash", AdaptationMode::Stable);
    assert_ne!(stable.effective(), none, "a mode");
    let elsewhere = under_mode("elm", AdaptationMode::Stable);
    assert_ne!(stable.effective(), elsewhere.effective(), "another agent");
    policies.set_mode(ASH, AdaptationMode::Stable);
    assert_eq!(policies.effective(), stable.effective(), "the same mode");
    policies.set_mode(ASH, AdaptationMode::Learning);
    assert_eq!(policies.effective(), none, "the mode put back");

    for hint in [cap(ELM, 5.0), prioritize(ELM, 2.0)] {
        policies.hint(hint);
        assert_ne!(policies.effective(), none, "{hint:?}");
        policies.clear_hints(ELM);
        assert_eq!(policies.effective(), none, "{hint:?} cleared");
    }
    assert_ne!(
        capped("elm", 5.0).effective(),
        capped("elm", 6.0).effective(),
        "another cap"
    );
}

/// **An agent's hints add up, the latest of each kind winning.** Clearing them
/// leaves the other agents', and every agent's mode.
#[test]
fn hints_add_up_until_they_are_cleared() {
    let mut policies = under_mode("ash", AdaptationMode::Stable);
    policies.hint(cap(ASH, 5.0));
    policies.hint(prioritize(ASH, 2.0));
    policies.hint(cap(ASH, 8.0));
    policies.hint(cap(ELM, 1.0));

    let ash = AgentHints {
        cap_ms: Some(8.0),
        priority: Some(2.0),
    };
    let elm = AgentHints {
        cap_ms: Some(1.0),
        priority: None,
    };
    assert_eq!(policies.hints(ASH), ash);
    assert_eq!(policies.all_hints(), &[(ASH, ash), (ELM, elm)].into());

    policies.clear_hints(ASH);
    assert_eq!(policies.hints(ASH), AgentHints::default());
    assert_eq!(policies.all_hints(), &[(ELM, elm)].into());
    assert_eq!(policies.mode(ASH), AdaptationMode::Stable);
}

/// **The journal lists every rule set, in the agents' order.**
///
/// Whatever order they were set in; a mode set to the default one is listed,
/// and an agent whose hints were cleared is not.
#[test]
fn policies_are_listed_in_the_agents_order() {
    let mut agents = [OAK, ASH, ELM];
    agents.sort();
    let [first, second, third] = agents;
    let mut policies = Policies::default();
    policies.set_mode(third, AdaptationMode::Stable);
    policies.set_mode(first, AdaptationMode::Learning);
    policies.set_mode(second, AdaptationMode::Manual(StrategyId::LowPower));
    for agent in [third, second, first] {
        policies.hint(cap(agent, 5.0));
    }
    policies.clear_hints(second);

    let (modes, hints) = policies.by_agent();

    let capped = AgentHints {
        cap_ms: Some(5.0),
        priority: None,
    };
    assert_eq!(
        modes,
        [
            (first, AdaptationMode::Learning),
            (second, AdaptationMode::Manual(StrategyId::LowPower)),
            (third, AdaptationMode::Stable),
        ]
    );
    assert_eq!(hints, [(first, capped), (third, capped)]);
}
