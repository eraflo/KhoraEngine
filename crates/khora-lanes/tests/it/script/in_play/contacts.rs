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

//! A contact the physics reports reaches the handler of a behavior attached by its component.

use khora_control::substrate::run_data_systems;
use khora_core::lane::OutputDeck;
use khora_core::physics::{collision_channel, Collision, CollisionKind};
use khora_core::script::engine_event_channel;
use khora_core::Runtime;
use khora_data::ecs::{TickPhase, Transform, World};

use super::behavior_session::{attach, int, Project, Session};

const MODULE: &str = "ai/guard.erg";

/// A guard attached as a component: it counts what touched and left it, and
/// despawns what touched it — so the handler's argument is checked too.
const COMPONENT_GUARD: Project = &[(
    MODULE,
    "behavior Guard {
         int touched = 0;
         int separated = 0;
         on Touched(Entity other) { touched += 1; other.Despawn(); }
         on Separated(Entity other) { separated += 1; }
     }",
)];

/// Puts `contact` through the engine's `Maintenance` systems — where
/// `collision_to_script` turns a contact into events — and hands what they
/// raised to `session`, for its next frame.
fn report_contact(session: &mut Session, contact: Collision) {
    let collisions = collision_channel();
    let raised = engine_event_channel();
    let mut runtime = Runtime::default();
    runtime.resources.insert(collisions.clone());
    runtime.resources.insert(raised.clone());
    collisions.send(contact);
    run_data_systems(
        &mut session.world,
        &runtime,
        &mut OutputDeck::new(),
        TickPhase::Maintenance,
    );
    for event in raised.drain() {
        session.send(event);
    }
}

/// **From a physics contact to the handler of a behavior attached by its
/// component** — no hand-built view: the contact goes through
/// `collision_to_script`, the flow projects the guard from its component,
/// the lane runs `on Touched` with the other entity in hand, and the field
/// it wrote is the `World`'s.
#[test]
fn a_contact_reaches_the_handler_of_a_behavior_attached_by_its_component() {
    let mut session = Session::new(World::new(), COMPONENT_GUARD);
    let guard = session.world.spawn(Transform::identity());
    attach(&mut session.world, guard, "Guard", &[]);
    let visitor = session.world.spawn(Transform::identity());
    session.frame(0.016);

    report_contact(
        &mut session,
        Collision {
            kind: CollisionKind::Started,
            a: visitor,
            b: guard,
        },
    );
    session.frame(0.016);

    assert_eq!(int(&session.world, guard, "Guard", "touched"), Some(1));
    assert!(
        !session.world.contains(visitor),
        "the handler was handed the entity that touched it"
    );

    report_contact(
        &mut session,
        Collision {
            kind: CollisionKind::Stopped,
            a: guard,
            b: visitor,
        },
    );
    session.frame(0.016);

    assert_eq!(int(&session.world, guard, "Guard", "separated"), Some(1));
    assert_eq!(
        int(&session.world, guard, "Guard", "touched"),
        Some(1),
        "a contact is heard once"
    );
}
