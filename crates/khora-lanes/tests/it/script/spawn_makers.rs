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

//! The lane hands the boundary each spawn with the entity whose behavior made it.

use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::math::{Quaternion, Vec3};
use khora_core::script::{CommandBuffer, WorldCommand};
use khora_data::flow::{ScriptInstance, ScriptProgram, ScriptView};
use khora_lanes::script::ScriptRuntime;

use super::declared_behaviors::program;
use super::script_lane_run::{run_lane, LaneFrame};

const MODULE: &str = "game/spawners.erg";

/// `Before` and `After` each spawn once; `Faulty`, between them, spawns then divides by zero.
const SOURCE: &str = "behavior Before {
    void Update(float dt) { Spawn(Vec3(1.0, 0.0, 0.0)); }
}
behavior Faulty {
    int zero = 0;
    void Update(float dt) {
        Spawn(Vec3(2.0, 0.0, 0.0));
        zero = 1 / zero;
    }
}
behavior After {
    void Update(float dt) { Spawn(Vec3(3.0, 0.0, 0.0)); }
}";

const fn entity(index: u32) -> EntityId {
    EntityId {
        index,
        generation: 1,
    }
}

/// The three behaviors, taking their turns in order on the entities 1, 2 and 3.
fn view() -> ScriptView {
    let behaviors = ["Before", "Faulty", "After"];
    let programs = behaviors.map(|behavior| ScriptProgram {
        module: MODULE.to_owned(),
        behavior: behavior.to_owned(),
    });
    let instances = [0, 1, 2].map(|program| ScriptInstance {
        entity: entity(program + 1),
        program,
        arrival: None,
        translation: Vec3::ZERO,
        rotation: Quaternion::IDENTITY,
        scale: Vec3::ONE,
        row: Vec::new(),
    });
    ScriptView {
        left_scope: Vec::new(),
        fixed_steps: 0,
        fixed_delta_seconds: 0.0,
        resumed: false,
        starts_over: false,
        delta_seconds: 0.016,
        input: Default::default(),
        components: Default::default(),
        programs: programs.into(),
        instances: instances.into(),
    }
}

/// Past what the deck already held, and past a turn whose commands are dropped.
#[test]
fn the_lane_hands_over_each_spawn_with_its_maker() {
    let mut runtime = ScriptRuntime::new();
    runtime.add_program(MODULE, program(MODULE, SOURCE));
    let mut deck = OutputDeck::new();
    let earlier = WorldCommand::Despawn { entity: entity(9) };
    deck.slot::<CommandBuffer>().push(earlier.clone());
    deck.slot::<CommandBuffer>()
        .push_made_by(entity(8), earlier);

    run_lane(LaneFrame::of(&view()), &mut runtime, u64::MAX, &mut deck);

    let commands = deck.slot::<CommandBuffer>();
    let handed = commands.as_slice().iter().enumerate();
    let handed = handed.map(|(n, command)| {
        let at = match command {
            WorldCommand::Spawn { position, .. } => Some(position.x),
            _ => None,
        };
        (at, commands.maker_of(n))
    });
    let handed: Vec<_> = handed.collect();
    let expected = [
        (None, None),
        (None, Some(entity(8))),
        (Some(1.0), Some(entity(1))),
        (Some(3.0), Some(entity(3))),
    ];
    assert_eq!(handed, expected);
}
