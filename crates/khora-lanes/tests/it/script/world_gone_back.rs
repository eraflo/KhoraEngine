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

//! **The lane starts over when the world went back.** On the frame its view
//! says so, it forgets every instance without a farewell and what they had yet
//! to hear, then each behavior arrives from its component and its companion.
//! The intake drops the mail that waited; what was loaded and measured stays.

use khora_core::ecs::entity::EntityId;
use khora_core::event::Channel;
use khora_core::lane::OutputDeck;
use khora_core::projection::Interest;
use khora_core::script::{engine_event_channel, EventQueue, ScriptEvent, ScriptReads, ScriptValue};
use khora_core::Runtime;
use khora_data::ecs::{Transform, World};
use khora_data::flow::{Flow, FlowContext, ScriptFlow, ScriptView};
use khora_lanes::script::{take_in, ScriptRuntime};
use khora_script::arena::Persisted;
use khora_script::reload::ScriptReload;
use khora_script::vm::Value;

use super::declared_behaviors::{attach, declared, program, recorded, restore, write_back};
use super::script_lane_run::{run_lane, LaneFrame};

const MODULE: &str = "world_gone_back.erg";

/// Two behaviors for one entity: a guard that says when it comes, loads and
/// leaves, and a scout. Each counts its steps and the hits it heard.
const SOURCE: &str = "behavior Guard {
    int steps = 0;
    int hits = 0;
    void OnSpawn() { this.Raise(Spawned()); }
    void OnLoad() { this.Raise(Loaded()); }
    void OnDespawn() { this.Raise(Bye()); }
    void Update(float dt) { steps += 1; }
    on Hit(int by) { hits += by; }
}
behavior Scout {
    int steps = 0;
    int hits = 0;
    void Update(float dt) { steps += 1; }
    on Hit(int by) { hits += by; }
}
event Spawned;
event Loaded;
event Bye;
event Hit(int by);";

/// The same module once edited, reading a component nothing projects yet.
const EDITED: &str = "component Beacon { int y = 0; }
behavior Guard {
    int steps = 0;
    void Update(float dt) { steps += 1; var b = this.Get(Beacon); }
}";

/// A world run frame by frame through the flow and the lane.
struct Game {
    world: World,
    flow: ScriptFlow,
    scripts: ScriptRuntime,
}

impl Game {
    fn new() -> Self {
        let (world, scripts) = declared(MODULE, SOURCE);
        Self {
            world,
            flow: ScriptFlow::default(),
            scripts,
        }
    }

    /// Spawns an entity running the behaviors named.
    fn spawn(&mut self, behaviors: &[&str]) -> EntityId {
        let entity = self.world.spawn(Transform::identity());
        for behavior in behaviors {
            attach(&mut self.world, entity, behavior, &[]);
        }
        entity
    }

    fn view(&mut self) -> ScriptView {
        let runtime = Runtime::default();
        let ctx = FlowContext {
            resumed: false,
            scope: None,
        };
        let selection = self.flow.select(&self.world, &runtime, ctx);
        self.flow.project(&self.world, &selection, &runtime)
    }

    /// One frame lent `fuel`, over what the world holds.
    fn frame_on(&mut self, fuel: u64) {
        let view = self.view();
        self.run(&view, fuel);
    }

    fn frame(&mut self) {
        self.frame_on(u64::MAX);
    }

    fn run(&mut self, view: &ScriptView, fuel: u64) {
        let mut deck = OutputDeck::new();
        run_lane(LaneFrame::of(view), &mut self.scripts, fuel, &mut deck);
        write_back(&mut self.world, self.scripts.last_report());
    }

    /// The first frame after the world became `world`: every pair arrives, as the
    /// flow has it, and the view says the scripts start over.
    fn frame_gone_back_to(&mut self, world: World) {
        self.world = world;
        self.flow = ScriptFlow::default();
        let mut view = self.view();
        view.starts_over = true;
        self.run(&view, u64::MAX);
    }

    /// Returns the names of the events waiting for the next frame.
    fn mail(&mut self) -> Vec<String> {
        let mail = self.scripts.take_pending();
        let names = mail.as_slice().iter().map(|event| event.name.clone());
        let names = names.collect();
        self.scripts.set_pending(mail);
        names
    }

    /// Queues a hit of `by` on `entity`, for the next frame.
    fn hit(&mut self, entity: EntityId, by: i64) {
        let mut mail: EventQueue = self.scripts.take_pending();
        mail.push(ScriptEvent::new(entity, "Hit").with(ScriptValue::Int(by)));
        self.scripts.set_pending(mail);
    }

    fn int(&self, entity: EntityId, behavior: &str, field: &str) -> Option<i64> {
        let program = self.scripts.program(MODULE)?;
        let slot = program.layout(behavior)?.slot_of(field)?;
        match self.scripts.peek(entity, behavior)?.fields.get(slot)? {
            Persisted::Scalar(Value::Int(value)) => Some(*value),
            _ => None,
        }
    }

    /// Returns a world as this one is now: a guard and scout at `entity`, its id kept.
    fn world_as_it_is(&self, entity: EntityId) -> World {
        let (mut world, _) = declared(MODULE, SOURCE);
        assert_eq!(world.spawn(Transform::identity()), entity, "set-up");
        for behavior in ["Guard", "Scout"] {
            let held = recorded(&self.world, entity, behavior).expect("written back");
            restore(&mut world, entity, behavior, &held);
        }
        world
    }
}

/// Returns a world with nothing in it, the scripts' components declared.
fn nothing_scripted() -> World {
    declared(MODULE, SOURCE).0
}

/// **A behavior there on both sides arrives as after a load**: from what the world
/// holds of it, its `OnLoad` run once and its `OnSpawn` not again.
#[test]
fn a_behavior_arrives_from_the_world_gone_back_to() {
    let mut game = Game::new();
    let guard = game.spawn(&["Guard", "Scout"]);
    game.frame();
    game.frame();
    let earlier = game.world_as_it_is(guard);
    let at = game.int(guard, "Guard", "steps").expect("it runs");
    for _ in 0..5 {
        game.frame();
    }
    assert_eq!(game.mail(), [""; 0], "premise: all it raised was heard");

    game.frame_gone_back_to(earlier);

    assert_eq!(game.mail(), ["Loaded"]);
    for behavior in ["Guard", "Scout"] {
        let steps = game.int(guard, behavior, "steps").expect("it runs");
        let known = at..=at + 1;
        assert!(known.contains(&steps), "{behavior}: {steps}, from {at}");
    }
}

/// **No farewell is bid by a world going back**: whoever is not in the view left with
/// the time undone. A later despawn is told as ever.
#[test]
fn starting_over_bids_no_farewell() {
    let mut game = Game::new();
    let guard = game.spawn(&["Guard", "Scout"]);
    let since = game.spawn(&["Guard"]);
    game.frame();
    let earlier = game.world_as_it_is(guard);
    game.frame();

    game.frame_gone_back_to(earlier);

    assert!(game.scripts.peek(since, "Guard").is_none(), "it is held");
    assert!(
        !game.mail().contains(&"Bye".to_owned()),
        "{:?}",
        game.mail()
    );
    game.frame();
    assert!(game.world.despawn(guard));
    game.frame();
    assert_eq!(game.mail(), ["Bye"]);
}

/// The same with nothing scripted in the world gone back to: every instance is
/// forgotten there and then, and no later frame bids it farewell.
#[test]
fn starting_over_with_nothing_scripted_forgets_them_all() {
    let mut game = Game::new();
    game.spawn(&["Guard", "Scout"]);
    game.frame();
    game.frame();

    game.frame_gone_back_to(nothing_scripted());
    assert_eq!(game.scripts.instance_count(), 0);
    assert_eq!(game.mail(), [""; 0]);

    game.spawn(&["Scout"]);
    game.frame();
    assert_eq!(game.mail(), [""; 0], "a farewell came later");
}

/// **What was not heard of the time undone never is**: the intake drops the mail that
/// waited, the lane the events it held. What was sent since the return is heard, once.
#[test]
fn mail_and_held_events_are_forgotten() {
    let mut game = Game::new();
    let guard = game.spawn(&["Guard", "Scout"]);
    game.frame();
    game.frame();
    let earlier = game.world_as_it_is(guard);
    // On an entity of several behaviors, each holds what it was not told.
    game.hit(guard, 3);
    game.frame_on(1);
    assert_eq!(game.scripts.last_report().deferred, 2, "premise");
    assert_eq!(game.mail(), [""; 0], "premise: held, not waiting");
    game.hit(guard, 100);

    // The channel was emptied at the return: it holds what was sent since.
    let sent_since = engine_event_channel();
    sent_since.send(ScriptEvent::new(guard, "Hit").with(ScriptValue::Int(5)));
    take_in(&mut game.scripts, Vec::new(), Some(&sent_since), None, true);
    game.frame_gone_back_to(earlier);

    for frame in 0..3 {
        for behavior in ["Guard", "Scout"] {
            let hits = game.int(guard, behavior, "hits");
            assert_eq!(hits, Some(5), "{behavior}, {frame} frames later");
        }
        game.frame();
    }
}

/// **What was loaded and measured outlives the return**: the programs, a reload that
/// waits for what it reads, the rate and the overhead of this machine.
#[test]
fn programs_waiting_reloads_and_measures_are_kept() {
    let mut game = Game::new();
    game.spawn(&["Guard", "Scout"]);
    for _ in 0..4 {
        game.frame();
    }
    let demand = Interest::<ScriptReads>::new();
    let intake = |scripts: &mut ScriptRuntime, reloads: Vec<ScriptReload>| {
        take_in(
            scripts,
            reloads,
            None::<&Channel<ScriptEvent>>,
            Some(&demand),
            false,
        );
    };
    let edited = program(MODULE, EDITED);
    let (before, after) = (
        game.scripts.program(MODULE).expect("loaded").fingerprint(),
        edited.fingerprint(),
    );
    let reload = ScriptReload {
        module: MODULE.to_owned(),
        program: Some(edited),
    };
    intake(&mut game.scripts, vec![reload]);
    let rate = game.scripts.rate();
    assert_ne!(rate, ScriptRuntime::new().rate(), "premise: measured");
    let installed = |game: &Game| game.scripts.program(MODULE).map(|p| p.fingerprint());
    assert_eq!(installed(&game), Some(before), "premise: the edit waits");

    game.frame_gone_back_to(nothing_scripted());

    assert_eq!(game.scripts.instance_count(), 0);
    assert_eq!(game.mail(), [""; 0], "no farewell");
    assert_eq!(installed(&game), Some(before));
    assert_eq!(game.scripts.rate(), rate);
    assert!(!game.scripts.overhead().is_zero(), "the overhead is lost");
    intake(&mut game.scripts, Vec::new());
    assert_eq!(installed(&game), Some(after), "the waiting edit is lost");
}
