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

//! **Scripts start over from their state when the world goes back.** A guard
//! returned to is what the checkpoint holds of it, through the whole road: the
//! return at the boundary, the intake, the flow, the lane, the writeback. What
//! was sent or half-heard since is never heard, and nobody is bid farewell.

use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use khora_agents::lane_agent::LaneAgent;
use khora_control::substrate::{run_data_systems, run_flows};
use khora_core::agent::gorna::StrategyId;
use khora_core::agent::{Activation, Agent};
use khora_core::ecs::entity::EntityId;
use khora_core::event::Channel;
use khora_core::lane::{LaneBus, OutputDeck, Reserve};
use khora_core::script::{engine_event_channel, ScriptEvent, ScriptValue, SCRIPT};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::time::{SharedTime, Time};
use khora_core::{EngineContext, Runtime};
use khora_data::ecs::{TickPhase, Transform, World};
use khora_io::checkpoints::{install_checkpoints, CheckpointHub};
use khora_io::scene_loads::install_scene_loading;
use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
use khora_lanes::script::ScriptRuntime;

use super::behavior_session::{attach, compile, declared_in, int, Project};
use super::fixtures::script_agent;

const MODULE: &str = "ai/guard.erg";

/// A guard whose attack winds up for a second, beside a ledger that counts what the
/// entity is told, and tells itself so.
const PROJECT: Project = &[(
    MODULE,
    r#"
behavior Guard {
    int spawned = 0;
    int loaded = 0;
    int fired = 0;
    int heard = 0;

    void OnSpawn() { spawned += 1; }
    void OnLoad() { loaded += 1; }
    void OnDespawn() { this.Raise(Bye()); }

    async void Attack() {
        await 1.0s;
        fired += 1;
    }

    on Spotted(int by) { Attack(); }
    on Hit(int by) { heard += by; }
}

behavior Ledger {
    int hits = 0;
    int echoes = 0;

    on Hit(int by) {
        hits += by;
        this.Raise(Echo(by));
    }
    on Echo(int by) { echoes += by; }
}

event Spotted(int by);
event Hit(int by);
event Echo(int by);
event Bye;
"#,
)];

/// A frame short enough for no wait to end in it.
const BLINK: f32 = 0.001;

/// What the world holds of one entity's two behaviors.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
    spawned: i64,
    loaded: i64,
    fired: i64,
    heard: i64,
    hits: i64,
    echoes: i64,
}

/// One running game, wired the way the engine wires one.
struct Session {
    world: World,
    agent: LaneAgent,
    scripts: Arc<Mutex<ScriptRuntime>>,
    events: Channel<ScriptEvent>,
    time: SharedTime,
    activation: Arc<Activation>,
    checkpoints: Arc<CheckpointHub>,
    runtime: Arc<Runtime>,
}

impl Session {
    fn new() -> Self {
        let program = compile(PROJECT, MODULE);
        let mut world = World::new();
        let declared = [declared_in(MODULE, &program)];
        let report = apply_declarations(&mut world, &mut DeclaredComponents::default(), &declared);
        assert!(report.refused.is_empty(), "{report:?}");
        let mut scripts = ScriptRuntime::new();
        scripts.add_program(MODULE, program);
        let scripts = Arc::new(Mutex::new(scripts));

        let events = engine_event_channel();
        let time: SharedTime = Arc::new(RwLock::new(Time::default()));
        let activation = Arc::new(Activation::new([SCRIPT]));
        let mut runtime = Runtime::default();
        runtime.services.insert(Arc::clone(&scripts));
        runtime.resources.insert(events.clone());
        runtime.resources.insert(Arc::clone(&time));
        runtime.resources.insert(Arc::clone(&activation));
        runtime.resources.insert(Reserve::new());
        install_scene_loading(&mut runtime);
        install_checkpoints(&mut runtime);
        let checkpoints = runtime.resources.get::<Arc<CheckpointHub>>().cloned();

        let mut agent = script_agent();
        crate::protocol::pin_with(&mut agent, StrategyId::Balanced, Duration::from_millis(50));
        Self {
            world,
            agent,
            scripts,
            events,
            time,
            activation,
            checkpoints: checkpoints.expect("`install_checkpoints` installs the hub"),
            runtime: Arc::new(runtime),
        }
    }

    /// Spawns an entity holding both behaviors.
    fn spawn_guard(&mut self) -> EntityId {
        let guard = self.world.spawn(Transform::identity());
        for behavior in ["Guard", "Ledger"] {
            attach(&mut self.world, guard, behavior, &[]);
        }
        guard
    }

    /// One frame of `delta` seconds, as the engine runs it.
    fn frame(&mut self, delta: f32) {
        self.frame_with(delta, |_| {});
    }

    /// The same, `update` run where the app's is: once the boundary is over.
    fn frame_with(&mut self, delta: f32, update: impl FnOnce(&Self)) {
        self.time.write_recovered().delta_seconds = delta;
        self.activation.settle();
        let mut deck = OutputDeck::new();
        let phase = TickPhase::Boundary;
        run_data_systems(&mut self.world, &self.runtime, &mut deck, phase);
        update(self);
        let phase = TickPhase::PreExtract;
        run_data_systems(&mut self.world, &self.runtime, &mut deck, phase);
        let mut bus = LaneBus::new();
        run_flows(&mut self.world, &mut bus, &self.runtime);
        if !self.activation.inactive().contains(&SCRIPT) {
            let permit = self.agent.contention();
            let id = Some(self.agent.id());
            let runtime = Arc::clone(&self.runtime);
            let mut ctx = EngineContext::for_agent(runtime, &bus, &mut deck, &permit, id);
            khora_agents::lane_agent::run_frame(&mut self.agent, &mut ctx);
        }
        let phase = TickPhase::Maintenance;
        run_data_systems(&mut self.world, &self.runtime, &mut deck, phase);
    }

    fn lay(&mut self) {
        self.checkpoints.lay(&mut self.world).expect("room");
    }

    /// Asks the world back: the next frame's boundary does it.
    fn go_back(&mut self) {
        assert!(self.checkpoints.go_back(&mut self.world));
    }

    /// Sends `event` to `target`, as the engine does.
    fn tell(&self, target: EntityId, event: &str, by: i64) {
        self.events
            .send(ScriptEvent::new(target, event).with(ScriptValue::Int(by)));
    }

    /// Returns the names of the events waiting for the next frame.
    fn mail(&self) -> Vec<String> {
        let mut scripts = self.scripts.lock_recovered();
        let mail = scripts.take_pending();
        let names = mail.as_slice().iter().map(|event| event.name.clone());
        let names = names.collect();
        scripts.set_pending(mail);
        names
    }

    fn is_running(&self, entity: EntityId) -> bool {
        self.scripts
            .lock_recovered()
            .peek(entity, "Guard")
            .is_some()
    }

    fn seen(&self, entity: EntityId) -> Seen {
        let of = |behavior: &str, field: &str| {
            int(&self.world, entity, behavior, field).expect("the entity holds the behavior")
        };
        Seen {
            spawned: of("Guard", "spawned"),
            loaded: of("Guard", "loaded"),
            fired: of("Guard", "fired"),
            heard: of("Guard", "heard"),
            hits: of("Ledger", "hits"),
            echoes: of("Ledger", "echoes"),
        }
    }
}

/// A guard hit once, 0.4 s into its attack, all it was told heard.
fn mid_attack() -> (Session, EntityId, Seen) {
    let mut session = Session::new();
    let guard = session.spawn_guard();
    session.frame(BLINK);
    session.tell(guard, "Hit", 1);
    session.frame(BLINK);
    session.frame(BLINK);
    session.tell(guard, "Spotted", 1);
    session.frame(BLINK);
    session.frame(0.4);
    let seen = session.seen(guard);
    let expected = Seen {
        spawned: 1,
        loaded: 0,
        fired: 0,
        heard: 1,
        hits: 1,
        echoes: 1,
    };
    assert_eq!(seen, expected, "premise");
    assert!(session.mail().is_empty(), "premise: {:?}", session.mail());
    (session, guard, seen)
}

/// **Scripts start over from their state**: the fields are the checkpoint's, `OnLoad`
/// ran once and `OnSpawn` never again, and the attack caught part-way ends once, after
/// the time it had left. The same at each return.
#[test]
fn scripts_start_over_from_their_state() {
    let (mut session, guard, laid) = mid_attack();
    let back = Seen { loaded: 1, ..laid };
    session.lay();

    for _ in 0..2 {
        session.tell(guard, "Hit", 3);
        session.frame(0.7);
        session.frame(BLINK);
        let played = session.seen(guard);
        assert!(played.fired == 1 && played.hits == 4, "premise: {played:?}");

        session.go_back();
        session.frame(0.1);
        assert_eq!(session.seen(guard), back, "0.5 s into the attack at most");
        session.frame(0.3);
        assert_eq!(session.seen(guard), back, "0.8 s into the attack at most");

        for _ in 0..3 {
            session.frame(0.7);
            assert_eq!(session.seen(guard), Seen { fired: 1, ..back });
        }
    }
}

/// **What was sent since is never heard**: not what waits on the engine's channel, nor
/// what a script raised, nor what a waiting body was not told yet. What is sent once the
/// world went back is.
#[test]
fn mail_and_held_events_of_the_time_undone_are_never_heard() {
    let (mut session, guard, laid) = mid_attack();
    let back = Seen { loaded: 1, ..laid };
    session.lay();
    // The ledger hears it and raises an echo; the guard, winding up, has yet to.
    session.tell(guard, "Hit", 3);
    session.frame(BLINK);
    assert_eq!(session.seen(guard), Seen { hits: 4, ..laid }, "premise");
    assert!(session.mail().contains(&"Echo".to_owned()), "premise");
    session.tell(guard, "Hit", 100);

    session.go_back();
    for _ in 0..3 {
        session.frame(BLINK);
        assert_eq!(session.seen(guard), back);
    }
    session.frame(1.0);
    session.frame(BLINK);
    let landed = Seen { fired: 1, ..back };
    assert_eq!(session.seen(guard), landed, "free to hear, it is told none");

    session.tell(guard, "Hit", 5);
    session.frame(BLINK);
    session.frame(BLINK);
    let told = Seen {
        heard: 6,
        hits: 6,
        echoes: 6,
        ..landed
    };
    assert_eq!(session.seen(guard), told);
}

/// **What the return's own frame sends once the world went back is heard, once**, by a
/// behavior free to hear it and by one whose body still waits, and nothing older is.
#[test]
fn an_event_sent_in_the_frame_of_the_return_is_heard_once() {
    let (mut session, guard, laid) = mid_attack();
    session.lay();
    session.tell(guard, "Hit", 3);
    session.frame(BLINK);
    assert!(session.mail().contains(&"Echo".to_owned()), "premise");
    session.tell(guard, "Hit", 100);

    session.go_back();
    session.frame_with(BLINK, |session| {
        assert!(!session.checkpoints.is_returning(), "premise: it is done");
        session.tell(guard, "Hit", 5);
    });
    let hit = Seen {
        loaded: 1,
        hits: 6,
        ..laid
    };
    assert_eq!(session.seen(guard), hit);
    session.frame(BLINK);
    assert_eq!(session.seen(guard), Seen { echoes: 6, ..hit });

    session.frame(1.0);
    for _ in 0..3 {
        session.frame(BLINK);
    }
    let landed = Seen {
        fired: 1,
        heard: 6,
        echoes: 6,
        ..hit
    };
    assert_eq!(session.seen(guard), landed);
}

/// **Nobody is bid farewell by a return**: a guard made since is forgotten without a
/// word, and one destroyed since is back, as it was.
#[test]
fn a_return_bids_no_farewell() {
    let (mut session, guard, laid) = mid_attack();
    session.lay();
    let since = session.spawn_guard();
    assert!(session.world.despawn(guard));
    session.frame(BLINK);
    assert_eq!(session.mail(), ["Bye"], "premise: a despawn is told");
    assert!(session.is_running(since) && !session.is_running(guard));

    session.go_back();
    session.frame(BLINK);

    assert_eq!(
        session.mail(),
        [""; 0],
        "the one made since left in silence"
    );
    assert!(session.is_running(guard) && !session.is_running(since));
    assert_eq!(session.seen(guard), Seen { loaded: 1, ..laid });
    session.frame(BLINK);
    assert_eq!(session.mail(), [""; 0]);
}

/// A return done while the scripts are off is learnt when they come back on: they start
/// over from the world gone back to, not from where they stopped.
#[test]
fn a_return_while_the_scripts_are_off_starts_them_over_once_back_on() {
    let (mut session, guard, laid) = mid_attack();
    session.lay();
    session.tell(guard, "Hit", 3);
    session.frame(0.7);
    assert_eq!(session.seen(guard).fired, 1, "premise");

    session.activation.deactivate(SCRIPT).expect("known");
    session.go_back();
    session.frame(BLINK);
    assert_eq!(session.seen(guard), laid, "no script ran");
    session.activation.activate(SCRIPT).expect("known");
    session.frame(BLINK);
    assert_eq!(session.seen(guard), Seen { loaded: 1, ..laid });

    session.frame(1.0);
    assert_eq!(session.seen(guard).fired, 1, "the attack ends");
    assert_eq!(session.seen(guard).loaded, 1, "it started over once");
}

/// **A game played after a stop spawns again**, as the editor's Play and Stop run it: the
/// checkpoint is laid before any script ran, so what goes back there has yet to spawn. From
/// the frame of the stop on, no script takes a turn on the world given back.
#[test]
fn a_play_after_a_stop_spawns_again() {
    let mut session = Session::new();
    session.activation.deactivate(SCRIPT).expect("known");
    let guard = session.spawn_guard();
    session.frame(BLINK);
    let found = session.seen(guard);
    let untouched = Seen {
        spawned: 0,
        loaded: 0,
        fired: 0,
        heard: 0,
        hits: 0,
        echoes: 0,
    };
    assert_eq!(found, untouched, "premise: no script ran");

    for _ in 0..3 {
        session.lay();
        session.activation.activate(SCRIPT).expect("known");
        session.frame(BLINK);
        let spawned = Seen {
            spawned: 1,
            ..found
        };
        assert_eq!(session.seen(guard), spawned, "a fresh start, not a load");
        session.tell(guard, "Hit", 1);
        session.tell(guard, "Spotted", 1);
        session.frame(BLINK);
        session.frame(1.5);
        let played = session.seen(guard);
        assert!(played.fired == 1 && played.hits == 1, "premise: {played:?}");
        let since = session.spawn_guard();
        session.tell(guard, "Hit", 100);

        session.activation.deactivate(SCRIPT).expect("known");
        session.go_back();
        assert!(session.checkpoints.keep(&mut session.world));
        for _ in 0..2 {
            session.frame(1.5);
            assert_eq!(session.seen(guard), found, "a script took a turn");
            assert_eq!(session.mail(), [""; 0]);
            assert!(!session.world.contains(since));
        }
        assert_eq!(session.checkpoints.laid(&session.world), 0);
    }
}
