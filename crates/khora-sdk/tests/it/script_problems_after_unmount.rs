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

//! **A project unmounted leaves nothing in the problems**: an
//! editor closing a project, or switching to another, must not keep showing
//! what was wrong with the closed project's scripts — its modules' compile
//! problems, and what their declarations left behind.

use crate::rig::{boot, frames, mount_landed, problems, registered, App, Scratch};
use khora_sdk::Runtime;

/// A project with a clean declaring module and a broken one, unmounted:
/// the broken one's error leaves, and the component the closed project
/// declared is no problem of the project open now.
#[test]
fn an_unmounted_project_leaves_no_problem_behind() {
    let project = Scratch::with_scripts(
        "script-problems-unmount",
        &[
            ("health.erg", "component Health { int hp = 1; }"),
            ("broken.erg", "fn float Bad() {\n    return Abs(true);\n}\n"),
        ],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    assert_eq!(
        mount_landed(&mut engine, &project.assets()),
        1,
        "the premise: one of the two modules compiles"
    );
    assert!(registered(&mut engine, "Health"), "the premise: registered");

    assert_eq!(
        problems(engine.runtime()).of_module("broken.erg"),
        (1, 0),
        "the premise"
    );

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    frames(&mut engine, 5);

    assert!(
        problems(engine.runtime()).all().is_empty(),
        "the closed project still shows: {:?}",
        problems(engine.runtime()).all()
    );
}
