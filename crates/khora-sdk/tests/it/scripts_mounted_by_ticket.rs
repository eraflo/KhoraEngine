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

//! **A mount gets a ticket, and its compile lands off the frame.** On a
//! running engine, `scripts::mount` keeps only its quick part in the call —
//! the watch, the misplaced files reported, the record of what the root
//! brings in — and files the compile: the `loading` family compiles it at the
//! background, and at a later frame's boundary its declarations are
//! registered, its programs queued, and its outcome filed under the ticket
//! for `scripts::outcome`. A mount filed before the boot is compiled by the
//! boot, before the game's `setup`. An unmount answers the root's mounts in
//! flight.

use std::sync::Arc;
use std::time::Duration;

use crate::rig::{
    boot, boot_setting_up, landed, problems, reads, registered, resource, switch_scripts, until,
    App, Scratch,
};
use khora_io::script::project_compiler::ScriptReload;
use khora_sdk::khora_core::lane::{Reserve, Staging};
use khora_sdk::khora_core::script::ComponentName;
use khora_sdk::prelude::ecs::Transform;
use khora_sdk::{EngineApp, EngineCore, Runtime};

/// Reads the collider it sits beside.
const GUARD: &str = "import \"engine/components.erg\";
                     behavior Guard {
                         float friction = 0.0;
                         void Update(float dt) {
                             if (var c = this.Get(Collider)) { friction = c.friction; }
                         }
                     }";

/// A type error on line 2, column 16.
const BROKEN: &str = "fn float Bad() {\n    return Abs(true);\n}\n";

const LANTERN: &str = "component Lantern { int lit = 0; }";

/// The modules whose program waits in the engine's reserve, left waiting.
fn queued<A: EngineApp>(engine: &EngineCore<A>) -> Vec<String> {
    let reserve = engine
        .runtime()
        .resources
        .get::<Reserve>()
        .expect("the engine holds the reserve");
    let taken = reserve.take::<ScriptReload>();
    let modules = taken
        .iter()
        .filter(|reload| reload.program.is_some())
        .map(|reload| reload.module.clone())
        .collect();
    let mut staging = Staging::new();
    staging.stage(taken);
    reserve.receive(staging);
    modules
}

/// **A mount lands its ticket off the frame.** `mount` returns a ticket and
/// compiles nothing in the call: no outcome yet, the broken module's error
/// not reported, the guard's reads not announced, `Guard` not registered.
/// Frames later the ticket lands `Ok(1)` — the guard compiled, the broken
/// module did not — and by then `Guard` is registered, its program queued,
/// its reads announced and the broken module's error reported.
#[test]
fn a_mount_lands_its_ticket_off_the_frame() {
    let project = Scratch::with_scripts("lands", &[("guard.erg", GUARD), ("broken.erg", BROKEN)]);
    let mut engine = boot(App::editing(), Runtime::new());

    let ticket = khora_sdk::scripts::mount(engine.runtime(), &project.assets())
        .expect("a root with scripts files a compile");

    assert_eq!(
        khora_sdk::scripts::outcome(engine.runtime(), ticket),
        None,
        "nothing landed in the call"
    );
    assert_eq!(
        problems(engine.runtime()).of_module("broken.erg"),
        (0, 0),
        "the call compiled the broken module"
    );
    assert!(
        reads(engine.runtime()).is_empty(),
        "the call announced reads: {:?}",
        reads(engine.runtime())
    );
    assert!(
        !registered(&mut engine, "Guard"),
        "the call registered `Guard`"
    );

    let outcome = landed(&mut engine, ticket);

    assert_eq!(outcome, Ok(1), "the guard compiled, the broken module not");
    assert!(
        registered(&mut engine, "Guard"),
        "landed means the declarations are registered"
    );
    assert!(
        queued(&engine).contains(&"guard.erg".to_owned()),
        "landed means the program is queued: {:?}",
        queued(&engine)
    );
    assert!(
        reads(engine.runtime()).contains(&ComponentName::new("Collider")),
        "the guard's reads are announced: {:?}",
        reads(engine.runtime())
    );
    assert_eq!(problems(engine.runtime()).of_module("broken.erg"), (1, 0));
    assert_eq!(
        khora_sdk::scripts::outcome(engine.runtime(), ticket),
        None,
        "an outcome is taken once"
    );
}

/// **Two mounts get two tickets, and both land.** A second mount of another
/// root while the first is in flight: each ticket lands its own outcome.
#[test]
fn two_mounts_in_flight_each_land_their_own_ticket() {
    let first = Scratch::with_scripts("first", &[("guard.erg", GUARD)]);
    let second = Scratch::with_scripts(
        "second",
        &[("lantern.erg", LANTERN), ("broken.erg", BROKEN)],
    );
    let mut engine = boot(App::editing(), Runtime::new());

    let one = khora_sdk::scripts::mount(engine.runtime(), &first.assets()).expect("a ticket");
    let two = khora_sdk::scripts::mount(engine.runtime(), &second.assets()).expect("a ticket");
    assert_ne!(one, two);

    assert_eq!(landed(&mut engine, one), Ok(1));
    assert_eq!(landed(&mut engine, two), Ok(1));
    assert!(registered(&mut engine, "Guard") && registered(&mut engine, "Lantern"));
}

/// **An unmount withdraws the mounts in flight.** Mounted, then unmounted
/// before any frame: the ticket lands `Err("unmounted")` at once, and
/// nothing of the root lands afterwards — `Lantern` never registers, the
/// guard's reads are never announced.
#[test]
fn an_unmount_withdraws_the_mounts_in_flight() {
    let project = Scratch::with_scripts(
        "withdrawn",
        &[("lantern.erg", LANTERN), ("guard.erg", GUARD)],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    let ticket = khora_sdk::scripts::mount(engine.runtime(), &project.assets()).expect("a ticket");

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());

    assert_eq!(
        khora_sdk::scripts::outcome(engine.runtime(), ticket),
        Some(Err("unmounted".to_owned())),
        "the unmount answers the mount in flight"
    );
    for frame in 1..=30 {
        engine.tick();
        assert!(
            !registered(&mut engine, "Lantern"),
            "frame {frame}: the withdrawn mount's declaration landed"
        );
        assert!(
            !reads(engine.runtime()).contains(&ComponentName::new("Collider")),
            "frame {frame}: the withdrawn mount's reads were announced"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        khora_sdk::scripts::outcome(engine.runtime(), ticket),
        None,
        "nothing lands over the withdrawal"
    );
}

/// **A root with nothing to compile files nothing**: a directory that does
/// not exist, or one with no script folder, gets no ticket.
#[test]
fn a_root_with_nothing_to_compile_gets_no_ticket() {
    let project = Scratch::new("nothing");
    let engine = boot(App::editing(), Runtime::new());

    assert_eq!(
        khora_sdk::scripts::mount(engine.runtime(), &project.assets().join("missing")),
        None,
        "a missing directory"
    );
    assert_eq!(
        khora_sdk::scripts::mount(engine.runtime(), &project.assets()),
        None,
        "a root with no script folder"
    );
}

// ─── Before the boot ────────────────────────────────────────────────────────

/// **A mount filed before the boot is compiled before `setup`.** A game
/// mounts its scripts into the runtime it boots with: the boot compiles them
/// inline, so its `setup` reads the ticket landed — `Ok(1)` — and attaches
/// the component they declare.
#[test]
fn a_mount_filed_before_the_boot_is_compiled_before_setup() {
    let project = Scratch::with_scripts("before-boot", &[("lantern.erg", LANTERN)]);
    let mut runtime = Runtime::new();
    khora_sdk::scripts::install(&mut runtime);
    let ticket = khora_sdk::scripts::mount(&runtime, &project.assets());
    assert!(ticket.is_some(), "the mount files a compile");

    let (_engine, (landed, attached)) =
        boot_setting_up(App::idle(), runtime, move |world, runtime| {
            let landed = ticket.and_then(|ticket| khora_sdk::scripts::outcome(runtime, ticket));
            let entity = world.spawn(Transform::identity());
            let attached = world.add_declared_component(entity, "Lantern", &[]);
            (landed, attached)
        });

    assert_eq!(landed, Some(Ok(1)), "setup reads the mount landed");
    assert_eq!(
        attached,
        Ok(()),
        "setup attaches what the mounted scripts declare"
    );
}

// ─── Unmounts that bring in no module of their own ──────────────────────────

/// **An unmount answers a mount in flight even when its root brings in no
/// module.** A root whose script folder is empty files a compile all the
/// same; unmounted before any frame, its ticket lands `Err("unmounted")` at
/// once, as any other root's does.
#[test]
fn an_unmount_withdraws_the_mount_of_an_empty_script_folder() {
    let project = Scratch::with_scripts("empty-folder", &[]);
    let engine = boot(App::editing(), Runtime::new());
    let ticket = khora_sdk::scripts::mount(engine.runtime(), &project.assets())
        .expect("a root with a script folder files a compile");

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());

    assert_eq!(
        khora_sdk::scripts::outcome(engine.runtime(), ticket),
        Some(Err("unmounted".to_owned())),
        "the unmount left the mount in flight unanswered"
    );
}

/// **An unmount answers a mount in flight even when another root still
/// brings in its modules.** Two roots each hold `lantern.erg`; the first is
/// mounted and landed, the second mounted, then unmounted before any frame:
/// its ticket lands `Err("unmounted")`, not the outcome of a compile of the
/// other root's file.
#[test]
fn an_unmount_withdraws_a_mount_whose_modules_another_root_brings_in() {
    let kept = Scratch::with_scripts("shared-kept", &[("lantern.erg", LANTERN)]);
    let closed = Scratch::with_scripts("shared-closed", &[("lantern.erg", LANTERN)]);
    let mut engine = boot(App::editing(), Runtime::new());
    let first = khora_sdk::scripts::mount(engine.runtime(), &kept.assets()).expect("a ticket");
    assert_eq!(landed(&mut engine, first), Ok(1));

    let second = khora_sdk::scripts::mount(engine.runtime(), &closed.assets()).expect("a ticket");
    khora_sdk::scripts::unmount(engine.runtime(), &closed.assets());

    assert_eq!(
        khora_sdk::scripts::outcome(engine.runtime(), second),
        Some(Err("unmounted".to_owned())),
        "the unmount left the mount in flight unanswered"
    );
}

/// The engine's compiler, holding each result it made until the test lets it
/// go: the compile stays out, its lease held, for as long as the test needs,
/// whatever the machine's load.
#[derive(Default)]
struct HeldCompiler {
    /// The engine's own compiler, made once the engine booted.
    inner: std::sync::OnceLock<Arc<dyn khora_io::script::project_compiler::ScriptCompiler>>,
    state: std::sync::Mutex<Held>,
    changed: std::sync::Condvar,
}

/// Whether a compile came back from the engine's compiler, and whether the
/// test let it go.
#[derive(Default)]
struct Held {
    compiled: bool,
    released: bool,
}

impl HeldCompiler {
    /// Waits, at most `secs` seconds, until a compile came back held.
    fn wait_compiled(&self, secs: u64) -> bool {
        let state = self.state.lock().expect("the held state");
        let (state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(secs), |held| !held.compiled)
            .expect("the held state");
        state.compiled
    }

    /// Lets every held compile go.
    fn release(&self) {
        self.state.lock().expect("the held state").released = true;
        self.changed.notify_all();
    }
}

impl khora_io::script::project_compiler::ScriptCompiler for HeldCompiler {
    fn compile(
        &self,
        request: &khora_io::script::project_compiler::CompileRequest,
    ) -> khora_io::script::project_compiler::Recompiled {
        self.compile_leased(request).0
    }

    fn compile_leased(
        &self,
        request: &khora_io::script::project_compiler::CompileRequest,
    ) -> (
        khora_io::script::project_compiler::Recompiled,
        Option<khora_sdk::khora_core::lane::Lease>,
    ) {
        let compiled = self
            .inner
            .get()
            .expect("the engine's compiler is made at setup")
            .compile_leased(request);
        let mut state = self.state.lock().expect("the held state");
        state.compiled = true;
        self.changed.notify_all();
        // Bounded, so a test that fails before releasing never hangs the run.
        let (_state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_secs(30), |held| !held.released)
            .expect("the held state");
        compiled
    }
}

/// **A mount whose compile is out when its root is unmounted still lands.**
/// The compile of a root with an empty script folder is taken by the
/// `loading` family and held out, its lease held; the root is unmounted
/// before its result is taken in: the result is abandoned with its lease, so
/// the unmount must have answered the ticket — it lands, `Err("unmounted")`,
/// rather than wait forever.
#[test]
fn a_mount_whose_compile_is_out_when_unmounted_still_lands() {
    let project = Scratch::with_scripts("out-when-unmounted", &[]);
    let held = Arc::new(HeldCompiler::default());
    let (provided, made) = (Arc::clone(&held), Arc::clone(&held));
    let app = App::idle().providing(move |runtime| {
        let compiler: Arc<dyn khora_io::script::project_compiler::ScriptCompiler> =
            provided.clone();
        runtime.resources.insert(compiler);
    });
    let app = app.setting_up(move |_, runtime| {
        let _ = made.inner.set(Arc::new(
            khora_io::script::project_compiler::ProjectCompiler::from_runtime(runtime),
        ));
        switch_scripts(runtime, false);
    });
    let mut engine = boot(app, Runtime::new());
    let ticket = khora_sdk::scripts::mount(engine.runtime(), &project.assets()).expect("a ticket");

    // Its result is held out.
    until(&mut engine, "the family to compile the request", |_| {
        held.wait_compiled(0)
    });
    assert!(
        resource::<Arc<khora_sdk::scripts::CompileHub>>(engine.runtime()).is_pending(ticket),
        "the ticket landed before its compile was out"
    );

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    held.release();

    // It fails when nothing lands.
    let _ = landed(&mut engine, ticket);
}
