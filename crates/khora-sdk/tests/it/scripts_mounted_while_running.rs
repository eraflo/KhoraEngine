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

//! Scripts mounted and unmounted on a running engine, through `&Runtime` —
//! as the editor does when a project opens or another replaces it.
//!
//! While the tool edits, what the mounted scripts declare registers, so the
//! World's registry lists the project's behaviors and components; what they
//! compiled to waits for the game to be played. Unmounting disarms the root,
//! orphans what it declared, and withdraws what never ran.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::rig::{
    boot, declared_by, frames, int, mount_landed, reads, registered, resource, spawn_with,
    switch_scripts, until, App, Scratch,
};
use khora_sdk::khora_core::script::ComponentName;
use khora_sdk::khora_data::ecs::ScriptRole;
use khora_sdk::{AssetWatch, EngineCore, Runtime};

/// Counts its announcements in a field.
const GREETER: &str = "behavior Greeter {
                           int greeted = 0;
                           void OnSpawn() { greeted += 1; }
                       }";

/// Reads the collider it sits beside.
const GUARD: &str = "import \"engine/components.erg\";
                     behavior Guard {
                         float friction = 0.0;
                         void Update(float dt) {
                             if (var c = this.Get(Collider)) { friction = c.friction; }
                         }
                     }";

/// Whether the engine's watch arms `root`.
fn watches(engine: &EngineCore<App>, root: &Path) -> bool {
    let root = std::fs::canonicalize(root).expect("the root exists");
    resource::<Arc<AssetWatch>>(engine.runtime())
        .roots()
        .iter()
        .any(|watched| std::fs::canonicalize(watched).ok().as_ref() == Some(&root))
}

// ─── Mounting ───────────────────────────────────────────────────────────────

/// **Scripts mounted on a running engine register while it edits.** The
/// mount's compile lands a few frames later, the one module compiled, and
/// `Greeter` registers as the behavior `greeter.erg` declares — before
/// anything is played.
#[test]
fn scripts_mounted_while_editing_register_what_they_declare() {
    let project = Scratch::with_scripts("mounted-while-running", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());

    assert_eq!(
        mount_landed(&mut engine, &project.assets()),
        1,
        "the one module compiled"
    );
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });

    let world = engine.game_world_mut().expect("bootstrapped").inner_world();
    let key = world.components().key_named("Greeter").expect("registered");
    let vtable = world.components().vtable(key).expect("a vtable");
    assert!(
        matches!(&vtable.script, Some(ScriptRole::Behavior { module, .. }) if module == "greeter.erg"),
        "the registry knows `Greeter` as greeter.erg's behavior: {:?}",
        vtable.script
    );
    assert_eq!(vtable.declared_by.as_deref(), Some("greeter.erg"));
}

/// **Nothing mounted runs before the game is played**, and once it is the
/// mounted program runs: the entity the tool gave `Greeter` while editing
/// arrives fresh and announces itself.
#[test]
fn scripts_mounted_while_editing_run_once_the_game_is_played() {
    let project = Scratch::with_scripts("mounted-while-running", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    let entity = spawn_with(&mut engine, "Greeter");

    frames(&mut engine, 30);
    assert_eq!(
        int(&mut engine, entity, "Greeter", "greeted"),
        Some(0),
        "out of the game, nothing ran"
    );

    switch_scripts(engine.runtime(), true);
    until(&mut engine, "OnSpawn to run once played", |engine| {
        int(engine, entity, "Greeter", "greeted") == Some(1)
    });
}

/// **The mount announces what each module reads**, as the pump does for a
/// recompiled one: by the time the mount lands, the guard's reads are
/// announced, so the flow projects the collider the frame the guard's
/// program is installed, rather than a frame late.
#[test]
fn mounting_announces_what_the_mounted_modules_read() {
    let project = Scratch::with_scripts("mounted-while-running", &[("guard.erg", GUARD)]);
    let mut engine = boot(App::editing(), Runtime::new());
    assert!(
        reads(engine.runtime()).is_empty(),
        "the premise: nothing read"
    );

    mount_landed(&mut engine, &project.assets());

    assert!(
        reads(engine.runtime()).contains(&ComponentName::new("Collider")),
        "the guard's reads are announced: {:?}",
        reads(engine.runtime())
    );
}

/// The mount arms its root on the engine's one watch.
#[test]
fn mounting_arms_the_root_on_the_engines_watch() {
    let project = Scratch::with_scripts("mounted-while-running", &[("greeter.erg", GREETER)]);
    let engine = boot(App::editing(), Runtime::new());

    khora_sdk::scripts::mount(engine.runtime(), &project.assets());

    assert!(
        watches(&engine, &project.assets()),
        "{:?}",
        resource::<Arc<AssetWatch>>(engine.runtime()).roots()
    );
}

/// **A root that is not there mounts nothing**: no module, no watch, no
/// panic — a packed build has no source tree.
#[test]
fn mounting_a_root_that_does_not_exist_compiles_nothing_and_watches_nothing() {
    let project = Scratch::with_scripts("mounted-while-running", &[]);
    let missing = project.assets().join("missing");
    let engine = boot(App::editing(), Runtime::new());

    assert_eq!(khora_sdk::scripts::mount(engine.runtime(), &missing), None);
    assert!(
        resource::<Arc<AssetWatch>>(engine.runtime())
            .roots()
            .is_empty(),
        "{:?}",
        resource::<Arc<AssetWatch>>(engine.runtime()).roots()
    );
}

/// **A mounted script hot-reloads while the tool edits.** A component added
/// to `greeter.erg` and saved registers within a few frames — the engine's
/// pump hears the root the mount armed.
#[test]
fn a_save_to_a_mounted_script_registers_while_editing() {
    let project = Scratch::with_scripts("mounted-while-running", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    std::thread::sleep(Duration::from_millis(150));

    project.write_script(
        "greeter.erg",
        &format!("{GREETER}\ncomponent Badge {{ int rank = 1; }}"),
    );

    until(
        &mut engine,
        "`Badge` to register after the save",
        |engine| registered(engine, "Badge"),
    );
}

// ─── Unmounting ─────────────────────────────────────────────────────────────

/// **Unmounting disarms the root and forgets what it announced**: a project
/// closed has nothing watched and reads nothing.
#[test]
fn unmounting_disarms_the_root_and_forgets_what_it_announced() {
    let project = Scratch::with_scripts("mounted-while-running", &[("guard.erg", GUARD)]);
    let mut engine = boot(App::editing(), Runtime::new());
    mount_landed(&mut engine, &project.assets());
    assert!(
        reads(engine.runtime()).contains(&ComponentName::new("Collider")),
        "the premise: the guard's reads are announced: {:?}",
        reads(engine.runtime())
    );

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());

    assert!(
        !watches(&engine, &project.assets()),
        "{:?}",
        resource::<Arc<AssetWatch>>(engine.runtime()).roots()
    );
    assert!(
        !reads(engine.runtime()).contains(&ComponentName::new("Collider")),
        "an unmounted module's reads are forgotten: {:?}",
        reads(engine.runtime())
    );
}

/// **What an unmounted root declared is orphaned**, as when its files are
/// deleted: still registered, kept with its data, declared by no module.
#[test]
fn unmounting_orphans_what_the_root_declared() {
    let project = Scratch::with_scripts("mounted-while-running", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        declared_by(engine, "Greeter").is_some()
    });

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to be orphaned", |engine| {
        declared_by(engine, "Greeter").is_none()
    });

    assert!(registered(&mut engine, "Greeter"), "kept, with its data");
}

/// **An unmounted root's programs never run.** They waited for Play while
/// the tool edited; once the root is unmounted, playing runs none of them —
/// the entity given `Greeter` keeps its default.
#[test]
fn an_unmounted_roots_programs_do_not_run_when_played() {
    let project = Scratch::with_scripts("mounted-while-running", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    let entity = spawn_with(&mut engine, "Greeter");

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    frames(&mut engine, 5);
    switch_scripts(engine.runtime(), true);
    frames(&mut engine, 60);

    assert_eq!(
        int(&mut engine, entity, "Greeter", "greeted"),
        Some(0),
        "a program of an unmounted root ran"
    );
}
