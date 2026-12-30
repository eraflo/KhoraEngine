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

//! `cargo xtask smoke`: runs the sandbox and the editor for a while and
//! checks their logs against `xtask/smoke.toml`.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use xtask::smoke::{watched_messages, Comparison, Ending, FrameTimes, KnownLine, Reference};

use super::close_request::ask_to_close;
use crate::exec::execute_command;
use crate::term::*;

/// The known lines, from the repository's root.
const REFERENCE: &str = "xtask/smoke.toml";

/// How long an application may take to end once asked to.
const CLOSE_WITHIN: Duration = Duration::from_secs(15);

/// How often a running application is looked at.
const POLL: Duration = Duration::from_millis(50);

/// The variable that has the engine write its decision journal, frame times included.
const JOURNAL_VAR: &str = "KHORA_RECORD_DECISIONS";

/// An application the command runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum App {
    /// The demo game.
    Sandbox,
    /// The editor, with no project.
    Editor,
}

impl App {
    /// Every application, in the order they run.
    const ALL: [Self; 2] = [Self::Sandbox, Self::Editor];

    /// Returns the application's package, which is its executable's name too.
    fn package(self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox",
            Self::Editor => "khora-editor",
        }
    }

    /// Returns how long it runs when the command line does not say.
    fn default_secs(self) -> u64 {
        match self {
            Self::Sandbox => 50,
            Self::Editor => 78,
        }
    }

    /// Returns the lines `reference` knows of it.
    fn known(self, reference: &Reference) -> &[KnownLine] {
        match self {
            Self::Sandbox => &reference.sandbox,
            Self::Editor => &reference.editor,
        }
    }
}

/// A started application, killed when dropped before its end.
struct Running(Child);

impl Running {
    /// Waits up to `limit` for the application to end by itself.
    fn wait_up_to(&mut self, limit: Duration) -> Result<Option<ExitStatus>> {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(Some(status));
            }
            if start.elapsed() >= limit {
                return Ok(None);
            }
            std::thread::sleep(POLL);
        }
    }

    /// Ends the application by force.
    fn kill(&mut self) -> Result<()> {
        self.0.kill()?;
        self.0.wait()?;
        Ok(())
    }

    /// Closes the application as its window's close button does, by force past [`CLOSE_WITHIN`].
    fn close(&mut self) -> Result<Ending> {
        if !cfg!(windows) {
            self.kill()?;
            return Ok(Ending::Killed);
        }
        let asked = ask_to_close(self.0.id());
        if let Some(status) = self.wait_up_to(CLOSE_WITHIN)? {
            return Ok(Ending::Closed {
                code: status.code(),
            });
        }
        self.kill()?;
        if asked == 0 {
            return Ok(Ending::NoWindow);
        }
        Ok(Ending::Hung {
            waited: CLOSE_WITHIN,
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Both fail on an application that already ended.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Builds and runs the applications one at a time, `only` one when named, each
/// for `secs` or its own default, and prints a report for each.
///
/// Logs and decision journals are written in `target/smoke/`.
///
/// # Errors
///
/// Fails when a build fails, when an application ends before its time, hangs
/// or fails at shutdown, or when its log holds a line `xtask/smoke.toml` does
/// not know.
pub fn run(only: Option<App>, secs: Option<u64>) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("xtask has no parent folder")?;
    let text = fs::read_to_string(root.join(REFERENCE))
        .with_context(|| format!("cannot read {REFERENCE}"))?;
    let reference = Reference::parse(&text).with_context(|| format!("cannot use {REFERENCE}"))?;
    let apps: Vec<App> = match only {
        Some(app) => vec![app],
        None => App::ALL.to_vec(),
    };

    print_task_start("Smoke Run", ROCKET, CYAN);
    let mut build = vec!["build"];
    for app in &apps {
        build.extend(["-p", app.package()]);
    }
    execute_command("cargo", &build, "Build")?;

    // This command runs from the folder cargo builds the applications in.
    let program = std::env::current_exe()?;
    let built = program.parent().context("xtask runs from no folder")?;
    let out = root.join("target").join("smoke");
    fs::create_dir_all(&out)?;

    let mut failed = Vec::new();
    for app in apps {
        let duration = Duration::from_secs(secs.unwrap_or_else(|| app.default_secs()));
        let known = app.known(&reference);
        if !check(app, duration, known, root, built, &out)? {
            failed.push(app.package());
        }
    }
    if failed.is_empty() {
        print_success("Smoke run clean");
        return Ok(());
    }
    anyhow::bail!("smoke run failed: {}", failed.join(", "))
}

/// Runs `app` for `duration`, prints its report and returns whether it is clean.
fn check(
    app: App,
    duration: Duration,
    known: &[KnownLine],
    root: &Path,
    built: &Path,
    out: &Path,
) -> Result<bool> {
    let name = app.package();
    let log_path = out.join(format!("{name}.log"));
    let journal = out.join(format!("{name}.json"));
    if journal.exists() {
        fs::remove_file(&journal)?;
    }
    println!(
        "\n{BOLD}{name}{RESET}: running {} s, log in {}",
        duration.as_secs(),
        log_path.display()
    );
    let ending = run_for(app, duration, root, built, &log_path, &journal)?;

    let log = String::from_utf8_lossy(&fs::read(&log_path)?).into_owned();
    let messages = watched_messages(&log);
    let comparison = Comparison::of(&messages, known);
    let failure = ending.failure(&log);

    print_frames(&journal);
    print_comparison(messages.len(), &comparison);
    if ending == Ending::Killed {
        println!("  shutdown: not checked on this platform (ended by force)");
    }
    if let Some(failure) = &failure {
        print_error(&format!("{name}: {failure}"));
    }
    let clean = failure.is_none() && comparison.is_clean();
    if clean {
        print_success(&format!("{name} is clean"));
    }
    Ok(clean)
}

/// Runs `app` for `duration`, its output in `log`, and returns how it ended.
fn run_for(
    app: App,
    duration: Duration,
    root: &Path,
    built: &Path,
    log: &Path,
    journal: &Path,
) -> Result<Ending> {
    let program: PathBuf = built.join(format!("{}{}", app.package(), std::env::consts::EXE_SUFFIX));
    let output = File::create(log)?;
    let start = Instant::now();
    let child = Command::new(&program)
        .current_dir(root)
        .env_remove("RUST_LOG")
        .env(JOURNAL_VAR, journal)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .spawn()
        .with_context(|| format!("cannot start {}", program.display()))?;
    let mut running = Running(child);
    match running.wait_up_to(duration)? {
        Some(status) => Ok(Ending::Early {
            code: status.code(),
            after: start.elapsed(),
        }),
        None => running.close(),
    }
}

/// Prints the frames `journal` counts, or why there are none to print.
fn print_frames(journal: &Path) {
    let read = fs::read_to_string(journal)
        .map_err(anyhow::Error::from)
        .and_then(|text| FrameTimes::from_journal(&text));
    match read {
        Ok(Some(frames)) => println!(
            "  frames: {}, work per frame {:.1} ms on average, {:.1} ms at worst, {} over target",
            frames.count,
            frames.mean.as_secs_f64() * 1000.0,
            frames.worst.as_secs_f64() * 1000.0,
            frames.over_target
        ),
        Ok(None) => println!("  frames: none recorded"),
        Err(error) => println!("  frames: no decision journal to read ({error})"),
    }
}

/// Prints what `comparison` found among `watched` messages.
fn print_comparison(watched: usize, comparison: &Comparison) {
    println!(
        "  log: {watched} warnings, errors and panics, {} unknown",
        comparison.unknown.len()
    );
    for known in &comparison.missing {
        println!(
            "  {YELLOW}no longer seen:{RESET} {} ({})",
            known.line, known.why
        );
    }
    let mut unknown: Vec<(String, usize)> = Vec::new();
    for message in comparison.unknown.iter().map(ToString::to_string) {
        match unknown.iter_mut().find(|(known, _)| *known == message) {
            Some((_, count)) => *count += 1,
            None => unknown.push((message, 1)),
        }
    }
    for (message, count) in unknown {
        println!("  {RED}unknown, {count} times:{RESET} {message}");
    }
    for (known, count) in &comparison.too_many {
        println!(
            "  {RED}seen {count} times, {} at most:{RESET} {}",
            known.at_most.unwrap_or(usize::MAX),
            known.line
        );
    }
}
