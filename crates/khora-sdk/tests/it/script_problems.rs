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

//! **One surface for what is wrong with the scripts**: every
//! application holds the engine's `Problems`, and the three places
//! that find a problem fill it — a mount's compile of every module, the
//! registration of what they declare, and the instances running once the
//! game is played. A tool reads them from there, located.

use std::sync::Arc;

use crate::rig::{
    boot, mount_landed, problems, registered, spawn_with, switch_scripts, until, App, Scratch,
};
use khora_sdk::khora_core::problems::{Problem, ProblemSeverity, Problems};
use khora_sdk::{EngineCore, Runtime};

/// A type error on line 2, column 16.
const TYPE_ERROR: &str = "fn float Bad() {\n    return Abs(true);\n}\n";

/// A parse error on line 2, column 9.
const PARSE_ERROR: &str = "// a broken helper\nfn void ( ) { }\n";

/// A behavior that compiles with one warning, line 3, column 10.
const UNREACHABLE_ARM: &str = "behavior Guard {\n    void Update(float dt) { match (n) { int x => { }\n         _ => { } } }\n    int n = 0;\n}\n";

/// An `Update` that faults on its first run: an integer divided by zero.
const DIVIDER: &str = "behavior Divider {
                           int zero = 0;
                           int n = 1;
                           void Update(float dt) { n = n / zero; }
                       }";

/// The problems located in `module`.
fn in_module(engine: &EngineCore<App>, module: &str) -> Vec<Problem> {
    problems(engine.runtime())
        .all()
        .into_iter()
        .filter(|problem| problem.module.as_deref() == Some(module))
        .collect()
}

// ─── The surface ────────────────────────────────────────────────────────────

/// **Every application holds the engine's `Problems`** — put in place
/// by `scripts::install` with the rest of what scripting needs.
#[test]
fn installing_scripting_puts_the_script_problems_in_place() {
    let mut runtime = Runtime::new();
    khora_sdk::scripts::install(&mut runtime);
    assert!(runtime.resources.get::<Arc<Problems>>().is_some());

    let engine = boot(App::editing(), Runtime::new());
    assert!(
        problems(engine.runtime()).all().is_empty(),
        "nothing mounted, nothing wrong"
    );
}

// ─── Compiling ──────────────────────────────────────────────────────────────

/// **A mount reports the located errors of a module that does not
/// compile**, and nothing about the one beside it that does — by the time
/// it lands.
#[test]
fn mounting_reports_the_located_errors_of_a_module_that_does_not_compile() {
    let project = Scratch::with_scripts(
        "script-problems",
        &[
            ("broken.erg", TYPE_ERROR),
            ("good.erg", "fn void Fine() { }\n"),
        ],
    );
    let mut engine = boot(App::editing(), Runtime::new());

    assert_eq!(
        mount_landed(&mut engine, &project.assets()),
        1,
        "the good module compiled"
    );

    let reported = in_module(&engine, "broken.erg");
    assert_eq!(reported.len(), 1, "{:?}", problems(engine.runtime()).all());
    assert_eq!(reported[0].severity, ProblemSeverity::Error);
    assert_eq!((reported[0].line, reported[0].column), (2, 16));
    assert_eq!(reported[0].message, "expected `float`, found `bool`");
    assert_eq!(problems(engine.runtime()).of_module("good.erg"), (0, 0));
}

/// **An imported module's error is reported under that module, once** —
/// though the mount compiles it as itself and inside its importer.
#[test]
fn mounting_reports_an_imported_modules_error_under_it_once() {
    let project = Scratch::with_scripts(
        "script-problems",
        &[
            ("helper.erg", PARSE_ERROR),
            ("main.erg", "import \"helper.erg\";\nfn void Main() { }\n"),
        ],
    );
    let mut engine = boot(App::editing(), Runtime::new());

    mount_landed(&mut engine, &project.assets());

    let parse_errors: Vec<Problem> = problems(engine.runtime())
        .all()
        .into_iter()
        .filter(|problem| problem.message == "expected a function name, found `(`")
        .collect();
    assert_eq!(
        parse_errors.len(),
        1,
        "once: {:?}",
        problems(engine.runtime()).all()
    );
    assert_eq!(parse_errors[0].module.as_deref(), Some("helper.erg"));
    assert_eq!((parse_errors[0].line, parse_errors[0].column), (2, 9));
}

/// **A mount reports the warnings of a module that compiled**, and the
/// module is loaded all the same.
#[test]
fn mounting_reports_the_warnings_of_a_module_that_compiled() {
    let project = Scratch::with_scripts("script-problems", &[("guard.erg", UNREACHABLE_ARM)]);
    let mut engine = boot(App::editing(), Runtime::new());

    assert_eq!(
        mount_landed(&mut engine, &project.assets()),
        1,
        "a warning does not stop a module"
    );

    let reported = in_module(&engine, "guard.erg");
    assert_eq!(reported.len(), 1, "{:?}", problems(engine.runtime()).all());
    assert_eq!(reported[0].severity, ProblemSeverity::Warning);
    assert_eq!((reported[0].line, reported[0].column), (3, 10));
    assert_eq!(problems(engine.runtime()).of_module("guard.erg"), (0, 1));
}

// ─── Registering ────────────────────────────────────────────────────────────

/// **A component two mounted modules declare is reported while the tool
/// edits**: an error naming it and both modules.
#[test]
fn a_component_two_mounted_modules_declare_is_reported_while_editing() {
    let project = Scratch::with_scripts(
        "script-problems",
        &[
            ("a.erg", "component Health { int hp = 1; }"),
            ("b.erg", "component Health { int current = 1; }"),
        ],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());

    until(&mut engine, "the clash to be reported", |engine| {
        problems(engine.runtime())
            .all()
            .iter()
            .any(|problem| problem.message.contains("`Health`"))
    });

    let clash = problems(engine.runtime())
        .all()
        .into_iter()
        .find(|problem| problem.message.contains("`Health`"))
        .expect("reported");
    assert_eq!(clash.severity, ProblemSeverity::Error);
    assert!(
        clash.message.contains("a.erg") && clash.message.contains("b.erg"),
        "both modules named: {}",
        clash.message
    );
}

// ─── Running ────────────────────────────────────────────────────────────────

/// **An instance faulted once the game is played is reported**, naming its
/// entity and its behavior.
#[test]
fn a_faulted_instance_is_reported_once_the_game_is_played() {
    let project = Scratch::with_scripts("script-problems", &[("divider.erg", DIVIDER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Divider` to register", |engine| {
        registered(engine, "Divider")
    });
    let entity = spawn_with(&mut engine, "Divider");
    assert!(
        problems(engine.runtime()).all().is_empty(),
        "the premise: nothing ran, nothing wrong"
    );

    switch_scripts(engine.runtime(), true);
    until(&mut engine, "the fault to be reported", |engine| {
        problems(engine.runtime())
            .all()
            .iter()
            .any(|problem| problem.entity == Some(entity))
    });

    let fault = problems(engine.runtime())
        .all()
        .into_iter()
        .find(|problem| problem.entity == Some(entity))
        .expect("reported");
    assert_eq!(fault.severity, ProblemSeverity::Error);
    assert_eq!(fault.behavior.as_deref(), Some("Divider"));
}
