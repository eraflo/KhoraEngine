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

//! A tool limiting its scripts to a marker the scripts declare: only the
//! marked entity's behavior runs, and the DCC counts the scoped family as on.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::rig::{boot, boot_setting_up, frames, int, resource, until, App, Scratch};
use khora_sdk::prelude::ecs::Transform;
use khora_sdk::{Activation, AgentId, EngineCore, Runtime};

const SCRIPT: AgentId = khora_sdk::khora_core::script::SCRIPT;

/// A marker, and a behavior counting its announcements in a field.
const PREVIEW: &str = "component Preview {}
                       behavior Greeter {
                           int greeted = 0;
                           void OnSpawn() { greeted += 1; }
                       }";

/// **Scripts scoped to a declared marker run only the marked behavior.** The
/// marked greeter announces itself; the unmarked one, ticked as long and
/// more, never does.
#[test]
fn scripts_scoped_to_a_declared_marker_run_only_the_marked_behaviour() {
    let project = Scratch::with_scripts("scoped-scripts", &[("preview.erg", PREVIEW)]);
    let (mut engine, (marked, outside)) =
        boot_setting_up(App::idle(), project.mounted(), |world, runtime| {
            let scoped = resource::<Arc<Activation>>(runtime).scope(SCRIPT, "Preview");
            scoped.expect("the scripting family is known at setup");
            let [marked, outside] = [(); 2].map(|()| world.spawn(Transform::identity()));
            for (entity, name) in [
                (marked, "Greeter"),
                (marked, "Preview"),
                (outside, "Greeter"),
            ] {
                let attached = world.add_declared_component(entity, name, &[]);
                attached.expect("the mounted scripts declare it");
            }
            (marked, outside)
        });

    until(
        &mut engine,
        "the marked greeter to announce itself",
        |engine| int(engine, marked, "Greeter", "greeted") == Some(1),
    );
    frames(&mut engine, 10);

    assert_eq!(
        int(&mut engine, outside, "Greeter", "greeted"),
        Some(0),
        "outside the scope, nothing ran"
    );
    assert_eq!(
        int(&mut engine, marked, "Greeter", "greeted"),
        Some(1),
        "and the marked one announced itself once"
    );
}

/// **A scoped family is on for the DCC.** Off from setup, the scripts reach
/// the DCC's families off; scoped, they leave them.
#[test]
fn a_scoped_family_is_on_for_the_dcc() {
    let mut engine = boot(App::editing(), Runtime::new());
    let inactive = |engine: &mut EngineCore<App>| {
        engine
            .dcc()
            .map(|dcc| dcc.get_context().inactive)
            .expect("bootstrapped")
    };

    until(
        &mut engine,
        "the DCC to learn the scripts are off",
        |engine| inactive(engine) == BTreeSet::from([SCRIPT]),
    );

    resource::<Arc<Activation>>(engine.runtime())
        .scope(SCRIPT, "Preview")
        .expect("a known family");
    until(
        &mut engine,
        "the DCC to learn the scoped scripts are on",
        |engine| inactive(engine).is_empty(),
    );
}
