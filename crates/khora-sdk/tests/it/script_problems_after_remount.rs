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

//! **A project closed and opened again**: its components,
//! orphaned quietly by the close, are adopted by the reopen with nothing to
//! show — and a declaration its author deletes afterwards is a warning, as
//! in a project never closed.

use std::time::Duration;

use crate::rig::{boot, frames, landed, problems, registered, until, App, Scratch};
use khora_sdk::khora_core::problems::ProblemSeverity;
use khora_sdk::Runtime;

#[test]
fn a_reopened_project_shows_nothing_then_warns_of_a_later_deletion() {
    let project = Scratch::with_scripts(
        "script-problems-remount",
        &[("health.erg", "component Health { int hp = 1; }")],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Health` to register", |engine| {
        registered(engine, "Health")
    });

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    frames(&mut engine, 5);
    let reopened = khora_sdk::scripts::mount(engine.runtime(), &project.assets())
        .expect("the reopened project files a compile");
    assert_eq!(landed(&mut engine, reopened), Ok(1), "the reopen lands");
    assert!(
        problems(engine.runtime()).all().is_empty(),
        "reopened, yet: {:?}",
        problems(engine.runtime()).all()
    );
    std::thread::sleep(Duration::from_millis(150));

    project.write_script("health.erg", "fn void Nothing() { }\n");
    until(&mut engine, "the deletion to be reported", |engine| {
        !problems(engine.runtime()).all().is_empty()
    });

    let all = problems(engine.runtime()).all();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].severity, ProblemSeverity::Warning, "{all:?}");
    assert!(all[0].message.contains("`Health`"), "{all:?}");
}
