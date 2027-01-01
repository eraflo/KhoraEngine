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

//! A module saved empty for a frame — an editor's truncate-then-write caught
//! between its two halves — declares nothing and compiles to a program with
//! no behavior. The behavior's component stays in the world, orphaned, and
//! its instances live on. When the module comes back, every instance keeps
//! its values **by name**, as any other reload carries them.
//!
//! Driven by hand through the engine's reserve, where the `loading` family
//! stages what it compiles, so the order of what reaches the engine is the
//! test's, not a file watcher's.

use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::khora_core::script::ScriptValue;
use khora_sdk::prelude::ecs::Transform;
use khora_sdk::prelude::math::Vec3;
use khora_sdk::{EngineCore, Runtime};

use crate::rig::{boot_setting_up, field, int, resource, until, App, Scratch};
use khora_io::script::declarations::ScriptDeclarations;
use khora_io::script::project_compiler::{ProjectCompiler, Recompiled};
use khora_sdk::khora_core::lane::{Reserve, Staging};

const MODULE: &str = "mover.erg";

const MOVER: &str = "behavior Mover {
                         float speed = 1.5;
                         int ticks = 0;
                         void Update(float dt) { ticks += 1; }
                     }";

/// `MOVER` with a field inserted **above** the others: every slot after it
/// shifts by one.
const MOVER_WITH_EXTRA_FIRST: &str = "behavior Mover {
                                          int extra = 7;
                                          float speed = 1.5;
                                          int ticks = 0;
                                          void Update(float dt) { ticks += 1; }
                                      }";

/// Stages `compiled` into `reserve`, as a frame start hands a compile run's
/// staging over.
fn stage(reserve: &Reserve, compiled: Recompiled) {
    let mut staging = Staging::new();
    staging.stage(compiled.reloads);
    staging.stage(compiled.declarations);
    reserve.receive(staging);
}

/// Boots a game with no file watcher, whose setup attaches `Mover` with `speed = 2.0`.
///
/// What reaches it is what the test stages in the engine's reserve.
fn game(project: &Scratch) -> (EngineCore<App>, EntityId) {
    // Mounted before the bootstrap, as an application's launcher mounts:
    // the bootstrap keeps the reserve it finds, and registers what it
    // holds before `setup`.
    let compiled = ProjectCompiler::default().compile_all(&project.assets().join("scripts"));
    assert_eq!(compiled.reloads.len(), 1, "`{MODULE}` compiles");
    let reserve = Reserve::new();
    stage(&reserve, compiled);
    let mut runtime = Runtime::new();
    runtime.resources.insert(reserve);

    boot_setting_up(App::idle(), runtime, |world, _| {
        let entity = world.spawn(Transform::from_translation(Vec3::ZERO));
        let speed = [("speed", ScriptValue::Float(2.0))];
        let attached = world.add_declared_component(entity, "Mover", &speed);
        attached.expect("setup attaches `Mover`");
        entity
    })
}

/// Saves `MODULE` as `source` and stages what the compile makes of it: its
/// program, and what it declares now, nothing when it declares nothing.
fn save(engine: &EngineCore<App>, project: &Scratch, source: &str) {
    project.write_script(MODULE, source);
    let mut compiled = ProjectCompiler::default().compile_all(&project.assets().join("scripts"));
    assert_eq!(compiled.reloads.len(), 1, "it compiles");
    if compiled.declarations.is_empty() {
        compiled.declarations.push(ScriptDeclarations {
            module: MODULE.to_owned(),
            components: Vec::new(),
        });
    }
    stage(&resource(engine.runtime()), compiled);
}

/// **A reload carries an instance's values by name, even across a version of
/// its module that did not have the behavior.** Without it the instance keeps
/// its store laid out for the version before, and the field inserted above
/// `speed` shifts every value one slot down: `speed` takes what `ticks` held.
#[test]
fn a_field_inserted_after_an_emptied_save_keeps_every_value_by_name() {
    let project = Scratch::with_scripts("reload-after-an-emptied-module", &[(MODULE, MOVER)]);
    let (mut engine, mover) = game(&project);
    // Counted past what a reset to the default could reach in a frame or
    // two, so a count that started over is told from one carried on.
    until(&mut engine, "`Mover` to run three times", |engine| {
        int(engine, mover, "Mover", "ticks") >= Some(3)
    });
    let before = int(&mut engine, mover, "Mover", "ticks");

    save(&engine, &project, "");
    engine.tick();
    save(&engine, &project, MOVER_WITH_EXTRA_FIRST);
    until(&mut engine, "the module to come back", |engine| {
        int(engine, mover, "Mover", "extra") == Some(7)
    });

    assert_eq!(
        field(&mut engine, mover, "Mover", "speed"),
        Some(ScriptValue::Float(2.0)),
        "the value setup named"
    );
    let after = int(&mut engine, mover, "Mover", "ticks");
    assert!(
        after >= before,
        "`Mover` keeps the count it had, {before:?}: {after:?}"
    );
    until(&mut engine, "`Mover` to run on", |engine| {
        int(engine, mover, "Mover", "ticks") > before
    });
}
