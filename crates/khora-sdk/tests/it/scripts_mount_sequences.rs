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

//! Mounts and unmounts in sequence: a root mounted again after an unmount,
//! mounted twice, unmounted after its scripts left the disk, and two roots
//! holding a module of the same name.

use crate::rig::{
    boot, declared_by, frames, int, landed, mount_landed, reads, registered, spawn_with,
    switch_scripts, until, App, Scratch,
};
use khora_sdk::khora_core::script::ComponentName;
use khora_sdk::Runtime;

const GREETER: &str = "behavior Greeter {
                           int greeted = 0;
                           void OnSpawn() { greeted += 1; }
                       }";

const GUARD: &str = "import \"engine/components.erg\";
                     behavior Guard {
                         float friction = 0.0;
                         void Update(float dt) {
                             if (var c = this.Get(Collider)) { friction = c.friction; }
                         }
                     }";

// ─── One root, mounted again ────────────────────────────────────────────────

/// **A root unmounted and mounted again is declared by its modules again**:
/// the project closed and reopened adopts what its first opening orphaned.
#[test]
fn a_root_mounted_again_after_an_unmount_is_declared_by_its_modules_again() {
    let project = Scratch::with_scripts("remount-declares", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        declared_by(engine, "Greeter").is_some()
    });
    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to be orphaned", |engine| {
        declared_by(engine, "Greeter").is_none()
    });

    assert_eq!(mount_landed(&mut engine, &project.assets()), 1);

    until(&mut engine, "`Greeter` to be adopted again", |engine| {
        declared_by(engine, "Greeter").as_deref() == Some("greeter.erg")
    });
}

/// **A root mounted again runs when played**: the unmount withdrew its
/// first programs, the second mount sent them again.
#[test]
fn a_root_mounted_again_after_an_unmount_runs_when_played() {
    let project = Scratch::with_scripts("remount-runs", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    let entity = spawn_with(&mut engine, "Greeter");
    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    frames(&mut engine, 5);

    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    switch_scripts(engine.runtime(), true);

    until(&mut engine, "OnSpawn to run once played", |engine| {
        int(engine, entity, "Greeter", "greeted") == Some(1)
    });
}

/// **Unmounting and mounting a root in the same frame** — the editor
/// reopening its project — leaves it declared and its program to run.
#[test]
fn a_root_unmounted_and_mounted_in_one_frame_stays_declared_and_runs() {
    let project = Scratch::with_scripts("remount-same-frame", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    let entity = spawn_with(&mut engine, "Greeter");

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    let ticket = khora_sdk::scripts::mount(engine.runtime(), &project.assets())
        .expect("the root files a compile");
    assert_eq!(
        landed(&mut engine, ticket),
        Ok(1),
        "the mount filed after the unmount lands"
    );
    assert_eq!(
        declared_by(&mut engine, "Greeter").as_deref(),
        Some("greeter.erg")
    );

    switch_scripts(engine.runtime(), true);
    until(&mut engine, "OnSpawn to run once played", |engine| {
        int(engine, entity, "Greeter", "greeted") == Some(1)
    });
}

/// **A root mounted twice runs each behavior once**: the second mount is
/// not a second program, nor a second announcement on spawn.
#[test]
fn a_root_mounted_twice_runs_each_behavior_once() {
    let project = Scratch::with_scripts("mount-twice", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    let entity = spawn_with(&mut engine, "Greeter");

    switch_scripts(engine.runtime(), true);
    until(&mut engine, "OnSpawn to run once played", |engine| {
        int(engine, entity, "Greeter", "greeted") == Some(1)
    });
    frames(&mut engine, 30);
    assert_eq!(int(&mut engine, entity, "Greeter", "greeted"), Some(1));
}

/// **A root whose scripts left the disk still orphans what it declared on
/// unmount**: what the mount brought in is remembered, not re-read.
#[test]
fn unmounting_a_root_whose_scripts_were_deleted_orphans_what_it_declared() {
    let project = Scratch::with_scripts("unmount-deleted", &[("greeter.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        declared_by(engine, "Greeter").is_some()
    });

    std::fs::remove_dir_all(project.assets().join("scripts")).expect("the scripts leave");
    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());

    until(&mut engine, "`Greeter` to be orphaned", |engine| {
        declared_by(engine, "Greeter").is_none()
    });
    assert!(registered(&mut engine, "Greeter"), "kept, with its data");
}

// ─── Two roots, one module name ─────────────────────────────────────────────

/// **Switching between roots that each hold `main.erg`** — one project for
/// another — leaves the second's declaration adopted and the first's
/// orphaned.
#[test]
fn switching_between_roots_with_a_module_of_the_same_name_declares_the_second() {
    let first = Scratch::with_scripts(
        "switch-same-name-a",
        &[("main.erg", "component Foo { int a = 1; }")],
    );
    let second = Scratch::with_scripts(
        "switch-same-name-b",
        &[("main.erg", "component Bar { int b = 2; }")],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &first.assets());
    until(&mut engine, "`Foo` to register", |engine| {
        declared_by(engine, "Foo").is_some()
    });

    khora_sdk::scripts::unmount(engine.runtime(), &first.assets());
    khora_sdk::scripts::mount(engine.runtime(), &second.assets());

    until(&mut engine, "`Bar` adopted and `Foo` orphaned", |engine| {
        declared_by(engine, "Bar").as_deref() == Some("main.erg")
            && declared_by(engine, "Foo").is_none()
    });
}

/// **Unmounting one root leaves another mounted root's declarations alone**,
/// even when both hold a module called `main.erg`: the second root is still
/// mounted, so what its `main.erg` declares is still declared by it.
#[test]
fn unmounting_one_root_keeps_another_mounted_roots_declarations_of_the_same_module_name() {
    let first = Scratch::with_scripts(
        "same-name-decl-a",
        &[("main.erg", "component Foo { int a = 1; }")],
    );
    let second = Scratch::with_scripts(
        "same-name-decl-b",
        &[("main.erg", "component Bar { int b = 2; }")],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &first.assets());
    khora_sdk::scripts::mount(engine.runtime(), &second.assets());
    until(&mut engine, "`Bar` to be declared by main.erg", |engine| {
        declared_by(engine, "Bar").as_deref() == Some("main.erg")
    });

    khora_sdk::scripts::unmount(engine.runtime(), &first.assets());
    frames(&mut engine, 30);

    assert_eq!(
        declared_by(&mut engine, "Bar").as_deref(),
        Some("main.erg"),
        "the still-mounted root's `main.erg` lost its declaration"
    );
}

/// **Unmounting one root leaves another mounted root's program of the same
/// module name to run**: the second root's `main.erg` was not withdrawn.
#[test]
fn unmounting_one_root_keeps_another_mounted_roots_program_of_the_same_module_name() {
    let first = Scratch::with_scripts(
        "same-name-prog-a",
        &[("main.erg", "component Foo { int a = 1; }")],
    );
    let second = Scratch::with_scripts("same-name-prog-b", &[("main.erg", GREETER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &first.assets());
    khora_sdk::scripts::mount(engine.runtime(), &second.assets());
    until(&mut engine, "`Greeter` to register", |engine| {
        registered(engine, "Greeter")
    });
    let entity = spawn_with(&mut engine, "Greeter");

    khora_sdk::scripts::unmount(engine.runtime(), &first.assets());
    switch_scripts(engine.runtime(), true);

    until(
        &mut engine,
        "the still-mounted root's Greeter to run once played",
        |engine| int(engine, entity, "Greeter", "greeted") == Some(1),
    );
}

/// **Unmounting one root leaves another mounted root's reads announced**,
/// even when both hold a module called `main.erg`.
#[test]
fn unmounting_one_root_keeps_another_mounted_roots_reads_of_the_same_module_name() {
    let first = Scratch::with_scripts("same-name-reads-a", &[("main.erg", GREETER)]);
    let second = Scratch::with_scripts("same-name-reads-b", &[("main.erg", GUARD)]);
    let mut engine = boot(App::editing(), Runtime::new());
    let one = khora_sdk::scripts::mount(engine.runtime(), &first.assets()).expect("a ticket");
    let two = khora_sdk::scripts::mount(engine.runtime(), &second.assets()).expect("a ticket");
    assert!(landed(&mut engine, one).is_ok());
    assert!(landed(&mut engine, two).is_ok());
    assert!(
        reads(engine.runtime()).contains(&ComponentName::new("Collider")),
        "the premise: the guard's reads are announced: {:?}",
        reads(engine.runtime())
    );

    khora_sdk::scripts::unmount(engine.runtime(), &first.assets());

    assert!(
        reads(engine.runtime()).contains(&ComponentName::new("Collider")),
        "the still-mounted guard's reads were forgotten: {:?}",
        reads(engine.runtime())
    );
}
