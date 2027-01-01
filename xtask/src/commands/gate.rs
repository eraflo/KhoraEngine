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

//! `cargo gate`: runs what CI checks on this machine and prints how it went.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime};

use anyhow::{ensure, Context, Result};
use xtask::check::note_passed;
use xtask::gate::{
    draft_issue, gate_steps, run_gate, runs_fresh, summary, DraftContext, GateReport, Host, Inputs,
    Outcome, Receipts, Step, TreeState,
};
use xtask::lint::repo_root;

use crate::term::*;

/// The commands that print the version of each tool the steps run.
const VERSIONS: [&[&str]; 4] = [
    &["rustc", "-vV"],
    &["cargo", "-V"],
    &["cargo", "nextest", "--version"],
    &["cargo", "hakari", "--version"],
];

/// Where nextest writes the report of its `gate` profile, under the repository.
const TEST_REPORT: &str = "target/nextest/gate/junit.xml";

/// Where the gate keeps its receipts, under the repository.
const RECEIPTS: &str = "target/gate";

/// Where cargo writes the docs, under the repository.
const DOCS: &str = "target/doc";

/// Where the docs of former runs wait to be deleted, under the repository.
const OLD_DOCS: &str = "target/old-docs";

/// Where the gate writes the issue drafts, under the repository.
const DRAFTS: &str = "target/gate/unstable";

/// Runs what CI checks, fastest failure first, up to the first step that fails.
///
/// A step that already passed on this very tree is skipped, unless `fresh` or
/// under CI. A few failed tests are run again alone; one that passes there is
/// listed as unstable, with an issue draft under `target/gate/unstable/`. See
/// the book: contributing/setup.md, "The gate".
///
/// # Errors
///
/// Fails when a step fails.
pub fn gate(fresh: bool) -> Result<()> {
    let (start, began) = (Instant::now(), SystemTime::now());
    let root = repo_root();
    let receipts = Receipts::new(root.join(RECEIPTS));
    let ci = std::env::var("CI").ok();
    let mut host = Machine::new(root.clone());

    let report = run_gate(
        &mut host,
        &gate_steps(),
        &receipts,
        runs_fresh(fresh, ci.as_deref()),
    );

    let text = summary(&report, start.elapsed().as_secs_f64());
    if report.steps.iter().any(|step| !step.unstable.is_empty()) {
        if let Err(error) = print_drafts(&root, &report) {
            print_error(&format!("Cannot write the issue drafts: {error:#}"));
        }
    }
    println!("\n{BOLD}Gate{RESET}\n{text}");
    ensure!(report.passed(), "the gate failed");
    note_passed(&root, began)?;
    Ok(())
}

/// This machine, running the steps in the repository.
struct Machine {
    root: PathBuf,
    tools: Vec<String>,
}

impl Machine {
    fn new(root: PathBuf) -> Self {
        let tools = VERSIONS
            .iter()
            .map(|command| output_of(&root, command))
            .collect();
        Self { root, tools }
    }
}

impl Host for Machine {
    fn state(&mut self) -> Result<TreeState> {
        TreeState::read(&Inputs {
            root: self.root.clone(),
            cargo_home: std::env::var_os("CARGO_HOME")
                .map(PathBuf::from)
                .or_else(|| Some(std::env::home_dir()?.join(".cargo"))),
            env: std::env::vars_os()
                .map(|(name, value)| {
                    let text = |part: std::ffi::OsString| part.to_string_lossy().into_owned();
                    (text(name), text(value))
                })
                .collect(),
            tools: self.tools.clone(),
        })
        .inspect_err(|error| {
            print_error(&format!(
                "No step can be skipped, the tree cannot be read: {error:#}"
            ));
        })
    }

    fn run(&mut self, step: &Step) -> Result<i32> {
        print_task_start(step.name, GEAR, CYAN);
        let args: Vec<&str> = step.args.iter().map(String::as_str).collect();
        print_command_info("cargo", &args);
        // Nextest leaves the report of a former run when the build fails.
        match fs::remove_file(self.root.join(TEST_REPORT)) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).context("cannot delete the last test report");
            }
            _ => {}
        }
        if step.id == "docs" {
            set_docs_aside(&self.root)?;
        }
        let status = Command::new("cargo")
            .args(args)
            .envs(step.envs.iter().map(|(name, value)| (name, value)))
            // The gate judges the reference images on WARP, whatever the shell asks.
            .env_remove("KHORA_RENDER_ADAPTER")
            .current_dir(&self.root)
            .status()?;
        // A command killed by a signal has no code.
        Ok(status.code().unwrap_or(-1))
    }

    fn take_test_report(&mut self) -> Option<String> {
        fs::read_to_string(self.root.join(TEST_REPORT)).ok()
    }
}

/// Empties the docs' folder: moves it aside, and deletes it while the gate goes on.
///
/// After each crate rustdoc rewrites the files all crates share (the search
/// index, the implementors), and they grow at every run: left to pile up, they
/// made the docs twelve times slower.
fn set_docs_aside(root: &Path) -> Result<()> {
    let old = root.join(OLD_DOCS);
    fs::create_dir_all(&old)?;
    let moved = old.join(std::process::id().to_string());
    match fs::rename(root.join(DOCS), moved) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            return Err(error).context("cannot move the former docs, is one of them open?");
        }
        _ => {}
    }
    // What a gate that ended first left there goes with the next one.
    #[expect(
        clippy::disallowed_methods,
        reason = "the build tool runs no engine, and nothing waits for this"
    )]
    std::thread::spawn(move || fs::remove_dir_all(old));
    Ok(())
}

/// Writes the issue draft of each unstable test, and prints how to publish it.
///
/// A step that was skipped keeps the draft of the run that found its tests.
fn print_drafts(root: &Path, report: &GateReport) -> Result<()> {
    let context = DraftContext {
        commit: output_of(root, &["git", "describe", "--always", "--dirty"]),
        host: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        private_paths: private_paths(root),
    };
    fs::create_dir_all(root.join(DRAFTS))?;
    println!("\n{BOLD}{YELLOW}Unstable tests{RESET}: look for an open issue, else read the draft, then publish it.");
    for step in &report.steps {
        for test in &step.unstable {
            let draft = draft_issue(test, &context);
            let file = format!("{DRAFTS}/{}", draft.file_name);
            let path = root.join(&file);
            if step.outcome != Outcome::AlreadyPassed || !path.exists() {
                fs::write(&path, &draft.body)?;
            }
            println!("  gh issue list --state all --search \"{}\"", test.id.name);
            println!(
                "  gh issue create --title \"{}\" --body-file \"{file}\"",
                draft.title
            );
        }
    }
    Ok(())
}

/// Returns the paths a public issue must not show, with what stands for each.
fn private_paths(root: &Path) -> Vec<(String, String)> {
    let home = std::env::home_dir().map(|home| (home, "<home>"));
    [Some((root.to_path_buf(), "<repository>")), home]
        .into_iter()
        .flatten()
        .map(|(path, placeholder)| (path.to_string_lossy().into_owned(), placeholder.to_owned()))
        .collect()
}

/// Returns what `command` prints, or why it cannot run.
fn output_of(root: &Path, command: &[&str]) -> String {
    let output = Command::new(command[0])
        .args(&command[1..])
        .current_dir(root)
        .output();
    match output {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        Err(error) => format!("{command:?}: {error}"),
    }
}
