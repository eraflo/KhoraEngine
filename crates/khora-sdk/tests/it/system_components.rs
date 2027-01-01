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

//! A game never attaches a system: a system's component and
//! its state are the engine's, held by the one entity it keeps for the
//! system, so `GameWorld::add_declared_component` refuses both by name — as
//! it refuses a behavior's state — while the behaviors and components of the
//! same module attach.

use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::prelude::ecs::Transform;
use khora_sdk::DeclaredComponentError;

use crate::rig::world_declaring;

/// A system beside a behavior and a component, in one module.
const CLOCK: &str = "component Loot { int value = 1; }
                     behavior Guard { int hp = 10; }
                     system Clock {
                         int ticks = 0;
                         void Update(float dt) { ticks += 1; }
                     }";

/// **A system's component and its state are refused by name**, while the
/// module's behavior and component attach.
#[test]
fn a_systems_component_and_state_are_not_a_games_to_attach() {
    let mut world = world_declaring("clock.erg", CLOCK);
    for name in ["Clock", "Clock#state", "Guard", "Loot"] {
        let key = world.inner_world().components().key_named(name);
        assert!(key.is_some(), "the premise: `{name}` is registered");
    }
    let entity = world.spawn(Transform::identity());

    for name in ["Clock", "Clock#state"] {
        assert_eq!(
            world.add_declared_component(entity, name, &[]),
            Err(DeclaredComponentError::NotDeclared(name.to_owned())),
            "`{name}` is the engine's"
        );
    }
    world
        .add_declared_component(entity, "Guard", &[("hp", ScriptValue::Int(3))])
        .expect("the behavior attaches");
    world
        .add_declared_component(entity, "Loot", &[])
        .expect("the component attaches");
}
