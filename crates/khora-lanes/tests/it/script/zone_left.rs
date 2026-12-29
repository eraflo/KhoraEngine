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

//! **Leaving with a zone is not dying.** A behavior whose entity leaves the world with its zone
//! is forgotten without an `OnDespawn`; one destroyed says goodbye, whatever its zone does.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::lane::OutputDeck;
use khora_core::Runtime;
use khora_data::ecs::{EcsMaintenance, Transform, World};
use khora_data::flow::{Flow, FlowContext, ScriptFlow};
use khora_lanes::script::ScriptRuntime;

use super::declared_behaviors::{attach, declared, write_back};
use super::script_lane_run::{run_lane, LaneFrame};

const MODULE: &str = "zone_left.erg";

/// A guard whose goodbye is heard.
const SOURCE: &str = "behavior Guard {
    int steps = 0;
    void OnDespawn() { this.Raise(Bye()); }
    void Update(float dt) { steps += 1; }
}
event Bye;";

/// A world run frame by frame, its maintenance as the engine's.
struct Game {
    world: World,
    flow: ScriptFlow,
    scripts: ScriptRuntime,
    maintenance: EcsMaintenance,
}

impl Game {
    /// A game with a guard in the wood and another in the cave, two frames old.
    fn new() -> (Self, [EntityId; 2]) {
        let (mut world, scripts) = declared(MODULE, SOURCE);
        let guards = ["wood", "cave"].map(|zone| {
            world.set_active_zone(Some(ZoneId::named(zone)));
            let guard = world.spawn(Transform::identity());
            attach(&mut world, guard, "Guard", &[]);
            guard
        });
        let mut game = Self {
            world,
            flow: ScriptFlow::default(),
            scripts,
            maintenance: EcsMaintenance::new(),
        };
        assert_eq!([game.goodbyes(), game.goodbyes()], [0, 0]);
        (game, guards)
    }

    /// Runs a frame, and returns how many goodbyes it raised.
    fn goodbyes(&mut self) -> usize {
        let runtime = Runtime::default();
        let ctx = FlowContext {
            resumed: false,
            scope: None,
        };
        let selection = self.flow.select(&self.world, &runtime, ctx);
        let view = self.flow.project(&self.world, &selection, &runtime);
        let mut deck = OutputDeck::new();
        run_lane(LaneFrame::of(&view), &mut self.scripts, u64::MAX, &mut deck);
        write_back(&mut self.world, self.scripts.last_report());
        self.maintenance.tick(&mut self.world);
        let mail = self.scripts.take_pending();
        let heard = mail.as_slice().iter().filter(|event| event.name == "Bye");
        heard.count()
    }
}

#[test]
fn a_guard_that_leaves_with_its_zone_says_no_goodbye() {
    let (mut game, _) = Game::new();

    let wood = game.world.take_zone_out(ZoneId::named("wood"));

    assert_eq!([game.goodbyes(), game.goodbyes()], [0, 0]);
    assert_eq!(game.scripts.instance_count(), 1, "the cave's alone");
    drop(wood);
}

/// The zone may be let go of, and its ids given to others, before the scripts run.
#[test]
fn a_zone_forgotten_at_once_says_no_goodbye_either() {
    let (mut game, _) = Game::new();

    let wood = game.world.take_zone_out(ZoneId::named("wood"));
    game.world.forget_zone(wood);
    game.world.set_active_zone(None);
    let other = game.world.spawn(Transform::identity());
    attach(&mut game.world, other, "Guard", &[]);

    assert_eq!(game.goodbyes(), 0);
    assert_eq!(game.scripts.instance_count(), 2);
}

#[test]
fn a_guard_killed_before_its_zone_leaves_says_goodbye() {
    let (mut game, [guard, _]) = Game::new();

    assert!(game.world.despawn(guard));
    let wood = game.world.take_zone_out(ZoneId::named("wood"));

    assert_eq!([game.goodbyes(), game.goodbyes()], [1, 0]);
    drop(wood);
}

/// Back in the world, a guard is one like any other: killed there, it says goodbye.
#[test]
fn a_guard_back_with_its_zone_then_killed_says_goodbye() {
    for frames_away in [0, 1] {
        let (mut game, [guard, _]) = Game::new();
        let wood = game.world.take_zone_out(ZoneId::named("wood"));
        for _ in 0..frames_away {
            assert_eq!(game.goodbyes(), 0);
        }
        assert!(game.world.put_zone_in(wood).is_ok());
        assert_eq!(game.goodbyes(), 0);

        assert!(game.world.despawn(guard));

        assert_eq!([game.goodbyes(), game.goodbyes()], [1, 0], "{frames_away}");
    }
}
