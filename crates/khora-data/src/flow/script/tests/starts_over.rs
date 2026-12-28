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
//! The world put back under the scripts: every instance is forgotten and arrives again from
//! its component and its companion, as after a load.

use super::*;
use crate::ecs::{Role, ScriptRole};
use crate::flow::companion::companion_row;

/// A world where two entities run `Guard`, the first having run before: its companion says
/// it is in the state `Patrol`.
struct Guarded {
    world: World,
    guard: ComponentKey,
    state: ComponentKey,
    first: EntityId,
    second: EntityId,
}

/// What a guard in `state` left behind it.
fn in_state(state: &str) -> ScriptSnapshot {
    ScriptSnapshot {
        state: Some(state.to_owned()),
        ..ScriptSnapshot::default()
    }
}

/// The value of a `Guard#state` row that records `snapshot`.
fn recorded(snapshot: &ScriptSnapshot) -> ScriptValue {
    ScriptValue::Struct(companion_row(snapshot).expect("a row"))
}

/// Registers `Guard`'s state companion.
fn declare_state(world: &mut World) -> ComponentKey {
    let blank = companion_row(&ScriptSnapshot::default()).expect("a row");
    let fields = blank.into_iter().map(|(name, default)| PackedField {
        name,
        kind: FieldKind::Value,
        default,
    });
    let state = world.register_runtime_component(RuntimeComponentDecl {
        name: "Guard#state".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Runtime,
        resumable: true,
        layout: PackedLayout::new(fields.collect()).expect("a valid layout"),
    });
    let state = state.expect("it registers");
    let role = ScriptRole::BehaviorState {
        behavior: "Guard".to_owned(),
    };
    world.set_script_role(state, Some(role));
    state
}

fn guarded() -> Guarded {
    let mut world = World::new();
    let guard = declare_behavior(&mut world, "ai/guard.erg", "Guard");
    let state = declare_state(&mut world);
    let [first, second] = [100, 50].map(|health| {
        let entity = world.spawn(Transform::identity());
        attach_behavior(&mut world, entity, guard, health);
        entity
    });
    let patrol = recorded(&in_state("Patrol"));
    let added = world.add_runtime_component(first, state, &patrol);
    added.expect("new");
    Guarded {
        world,
        guard,
        state,
        first,
        second,
    }
}

impl Guarded {
    /// Plays on: the first guard is hurt and alert, the second is gone, a third came.
    fn play(&mut self) -> EntityId {
        self.world.end_run();
        // Its companion goes with it.
        assert!(self.world.remove_component_by_key(self.first, self.guard));
        attach_behavior(&mut self.world, self.first, self.guard, 7);
        let alert = recorded(&in_state("Alert"));
        let added = self
            .world
            .add_runtime_component(self.first, self.state, &alert);
        added.expect("new");
        assert!(self.world.despawn(self.second));
        let third = self.world.spawn(Transform::identity());
        attach_behavior(&mut self.world, third, self.guard, 30);
        self.world.end_run();
        third
    }

    /// Wipes the sheet laid last, between two frames.
    fn wipe(&mut self) {
        self.world.end_run();
        self.world.wipe_sheet().expect("a sheet is laid");
    }
}

/// What a guard of `health` arrives with, its companion recording `observed` if it has one.
fn arriving(health: i64, observed: Option<ScriptSnapshot>) -> Option<ScriptArrival> {
    Some(ScriptArrival {
        fields: vec![("health".to_owned(), ScriptValue::Int(health))],
        observed,
    })
}

/// The entity and the arrival of each instance of `view`.
fn arrivals(view: &ScriptView) -> Vec<(EntityId, Option<ScriptArrival>)> {
    let instances = view.instances.iter();
    instances
        .map(|instance| (instance.entity, instance.arrival.clone()))
        .collect()
}

/// **Every behavior arrives again after a wipe, as its photo held it.**
///
/// The one that ran on meanwhile, though its entity and its companion were there on both
/// sides of the wipe; and the one destroyed since. The one made since is no more.
#[test]
fn every_behavior_arrives_again_after_a_wipe() {
    let mut guarded = guarded();
    let mut flow = ScriptFlow::default();
    run(&mut flow, &guarded.world, true);
    guarded.world.lay_sheet();
    assert!(!run(&mut flow, &guarded.world, false).starts_over, "laid");
    guarded.play();
    let played = run(&mut flow, &guarded.world, false);
    assert!(!played.starts_over);
    assert_eq!(played.len(), 2, "the premise: the first and the third");

    guarded.wipe();
    let back = run(&mut flow, &guarded.world, false);

    assert!(back.starts_over);
    assert!(!back.resumed, "the scripts ran the frame before");
    assert_eq!(back.left_scope, [], "nothing left a scope");
    let expected = [
        (guarded.first, arriving(100, Some(in_state("Patrol")))),
        (guarded.second, arriving(50, None)),
    ];
    assert_eq!(arrivals(&back), expected);

    let after = run(&mut flow, &guarded.world, false);
    assert!(!after.starts_over, "for one frame");
    assert_eq!(
        arrivals(&after),
        [(guarded.first, None), (guarded.second, None)]
    );
}

/// **Nothing need have changed**: the instances' own state is not the world's, and a wipe
/// takes it back too. Two wipes between two frames start over once.
#[test]
fn each_frame_after_a_wipe_starts_over_whatever_changed() {
    let mut guarded = guarded();
    let mut flow = ScriptFlow::default();
    run(&mut flow, &guarded.world, true);
    guarded.world.lay_sheet();
    for wipes in [1, 2, 1] {
        for _ in 0..wipes {
            guarded.wipe();
        }
        let back = run(&mut flow, &guarded.world, false);
        assert!(back.starts_over, "after {wipes} wipes");
        assert!(back.instances.iter().all(|one| one.arrival.is_some()));
        guarded.world.end_run();
        assert!(!run(&mut flow, &guarded.world, false).starts_over);
    }
}

/// **A sheet laid or pressed starts nothing over**: the play goes on.
#[test]
fn laying_or_pressing_a_sheet_starts_nothing_over() {
    let mut guarded = guarded();
    let mut flow = ScriptFlow::default();
    run(&mut flow, &guarded.world, true);
    guarded.world.lay_sheet();
    let laid = run(&mut flow, &guarded.world, false);
    guarded.world.end_run();
    guarded.world.press_sheet().expect("a sheet is laid");
    let pressed = run(&mut flow, &guarded.world, false);
    for view in [laid, pressed] {
        assert!(!view.starts_over);
        assert!(view.instances.iter().all(|one| one.arrival.is_none()));
    }
}

/// **A world put back while the scripts were off is told of when they resume.**
#[test]
fn a_wipe_while_the_scripts_were_off_starts_over_as_they_resume() {
    assert_eq!(ScriptFlow::ROLE, Role::Serves(khora_core::script::SCRIPT));
    let mut guarded = guarded();
    let mut flow = ScriptFlow::default();
    run(&mut flow, &guarded.world, true);
    guarded.world.lay_sheet();
    guarded.play();
    run(&mut flow, &guarded.world, false);
    // The substrate skips the flow meanwhile.
    guarded.wipe();
    guarded.world.end_run();

    let back = run(&mut flow, &guarded.world, true);
    assert!(back.starts_over && back.resumed);
    assert_eq!(back.len(), 2);
    assert!(back.instances.iter().all(|one| one.arrival.is_some()));
}

/// **What left the scope since is forgotten with the rest.**
///
/// Back in it by the wipe, a guard arrives with its companion as after a load, not afresh as
/// one that comes back into the scope does; one in the scope on the sheet alone did not leave it.
#[test]
fn a_scope_left_since_is_forgotten_by_a_wipe() {
    let mut guarded = guarded();
    let preview = guarded
        .world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Preview".to_owned(),
            domain: SemanticDomain::Script,
            provenance: ComponentProvenance::Runtime,
            resumable: false,
            layout: PackedLayout::new(Vec::new()).expect("a valid layout"),
        });
    let preview = preview.expect("it registers");
    let (first, second) = (guarded.first, guarded.second);
    let mark = |world: &mut World, entity| {
        let marked = world.add_runtime_component(entity, preview, &ScriptValue::Unit);
        marked.expect("not in the scope yet");
    };
    let mut flow = ScriptFlow::default();
    let mut frame = |world: &World, resumed| {
        let runtime = Runtime::default();
        let scope = Some(preview);
        let selection = flow.select(world, &runtime, FlowContext { resumed, scope });
        flow.project(world, &selection, &runtime)
    };
    mark(&mut guarded.world, first);
    frame(&guarded.world, true);
    guarded.world.lay_sheet();
    guarded.world.end_run();
    assert!(guarded.world.remove_component_by_key(first, preview));
    mark(&mut guarded.world, second);
    let swapped = frame(&guarded.world, false);
    let left = [(first, "Guard".to_owned())];
    assert_eq!(swapped.left_scope, left, "the premise");

    guarded.wipe();
    let back = frame(&guarded.world, false);

    assert!(back.starts_over);
    assert_eq!(back.left_scope, []);
    let expected = [(first, arriving(100, Some(in_state("Patrol"))))];
    assert_eq!(arrivals(&back), expected);
}
