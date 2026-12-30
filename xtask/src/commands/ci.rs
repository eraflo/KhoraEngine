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

use crate::exec::*;
use crate::term::*;
use anyhow::Result;
use std::time::Instant;
use xtask::gate::ci_steps;

// Every command selects the same packages, targets and features: Cargo keeps
// one build per combination and shares nothing between them, so mixing flag
// sets recompiles the crates they touch.
const SCOPE: [&str; 3] = ["--workspace", "--all-targets", "--all-features"];

/// Builds every workspace crate, all targets and features.
pub fn build() -> Result<()> {
    print_task_start("Building All Crates", HAMMER, BLUE);
    println!(
        "{}💡 Info:{} Compiling all workspace crates with all features and targets",
        BOLD, RESET
    );
    execute_command("cargo", &["build", SCOPE[0], SCOPE[1], SCOPE[2]], "Build")?;
    Ok(())
}

/// Runs the workspace tests with nextest, the benches as smoke tests, then `xtask`'s tests.
pub fn test() -> Result<()> {
    print_task_start("Running All Tests", TEST_TUBE, GREEN);
    println!(
        "{}💡 Info:{} Running tests using cargo-nextest with all features, then the benches as smoke tests",
        BOLD, RESET
    );
    run_steps(&["tests", "bench-smoke-tests", "xtask-tests"])
}

/// Runs `cargo check` on every workspace crate, all targets and features.
pub fn check() -> Result<()> {
    print_task_start("Checking All Crates", MAGNIFIER, CYAN);
    println!(
        "{}💡 Info:{} Checking code for errors without building executables",
        BOLD, RESET
    );
    execute_command("cargo", &["check", SCOPE[0], SCOPE[1], SCOPE[2]], "Check")?;
    Ok(())
}

/// Checks the formatting of the whole workspace.
pub fn format() -> Result<()> {
    print_task_start("Formatting Code", BRUSH, MAGENTA);
    println!(
        "{}💡 Info:{} Checking code formatting (use 'cargo fmt --all' to auto-fix)",
        BOLD, RESET
    );
    run_steps(&["format"])
}

/// Runs clippy on every workspace crate, warnings denied.
pub fn clippy() -> Result<()> {
    print_task_start("Running Clippy", CLIPPY, YELLOW);
    println!(
        "{}💡 Info:{} Running Clippy linter with all features and warnings as errors",
        BOLD, RESET
    );
    run_steps(&["clippy"])
}

/// Runs build, test, check, format and clippy in turn, each even when one before failed.
///
/// # Errors
///
/// Fails when any of them failed.
pub fn all() -> Result<()> {
    println!("{}", crate::term::BANNER);
    println!("{}{}Starting full build pipeline...{}", BOLD, CYAN, RESET);
    println!(
        "{}💡 Pipeline:{} This will run build → test → check → format → clippy",
        BOLD, RESET
    );

    let start_time = Instant::now();
    let tasks = [
        ("Build Phase", build as fn() -> Result<()>),
        ("Test Phase", test),
        ("Check Phase", check),
        ("Format Phase", format),
        ("Clippy Phase", clippy),
    ];
    let total_tasks = tasks.len();
    let mut success_count = 0;

    for (i, (name, task_fn)) in tasks.iter().enumerate() {
        println!(
            "\n{}{}[{}/{}] {}{}",
            BOLD,
            BLUE,
            i + 1,
            total_tasks,
            name,
            RESET
        );
        if task_fn().is_ok() {
            success_count += 1;
        }
    }

    let total_duration = start_time.elapsed();
    println!(
        "\n{}{}╔═══════════════════════════════════════╗{}",
        BOLD, CYAN, RESET
    );
    println!(
        "{}{}║            PIPELINE SUMMARY           ║{}",
        BOLD, CYAN, RESET
    );
    println!(
        "{}{}╚═══════════════════════════════════════╝{}",
        BOLD, CYAN, RESET
    );

    if success_count == total_tasks {
        println!(
            "{}{} {} All {} tasks completed successfully! {}{}",
            BOLD, GREEN, CHECK, total_tasks, ROCKET, RESET
        );
    } else {
        println!(
            "{}{} ⚠ {}/{} tasks completed{}",
            BOLD, YELLOW, success_count, total_tasks, RESET
        );
    }

    println!(
        "{}{}Total time: {:.2}s{}",
        BOLD,
        BLUE,
        total_duration.as_secs_f64(),
        RESET
    );

    if success_count != total_tasks {
        anyhow::bail!(
            "Pipeline failed with {}/{} successful tasks.",
            success_count,
            total_tasks
        );
    }

    Ok(())
}

/// Runs the commands of CI named by `ids`, in CI's order, up to the first that fails.
fn run_steps(ids: &[&str]) -> Result<()> {
    for step in ci_steps().iter().filter(|step| ids.contains(&step.id)) {
        let args: Vec<&str> = step.args.iter().map(String::as_str).collect();
        execute_command("cargo", &args, step.name)?;
    }
    Ok(())
}
