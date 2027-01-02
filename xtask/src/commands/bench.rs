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

//! `cargo xtask bench`: runs the workspace's benches on two versions of the
//! code, each bench on one then on the other, and says what moved.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Context, Result};
use xtask::bench::{
    append, change_name, cpu_name, date_of, exactly, read_results, Change, Measure, Taken, Verdict,
};

use crate::term::*;

/// The recorded measures, from the repository's root.
const MEASURES: &str = "benchmarks/measures.jsonl";

/// Where the former code is built and results are left, from the repository's root.
const FOLDER: &str = "target/bench";

/// How both versions are built, whatever their own `Cargo.toml` says.
///
/// What counts is that they are built alike, and soon: the release profile's
/// link of the whole program takes ten times as long.
const PROFILE: [(&str, &str); 2] = [
    ("CARGO_PROFILE_BENCH_LTO", "off"),
    ("CARGO_PROFILE_BENCH_CODEGEN_UNITS", "16"),
];

/// What the recorded measures say of [`PROFILE`].
const BUILD: &str = "release, no LTO, 16 codegen units";

/// How many times more both versions run when one seems slower.
const AGAIN: usize = 2;

/// A version of the code, its benches built.
struct Version {
    /// What the measures say of it: its commit, and whether it has changes over it.
    commit: String,
    /// Each bench by name, with the program that holds it.
    benches: Vec<(String, PathBuf)>,
}

impl Version {
    /// Builds the benches of the code in `root` and lists those matching `filter`.
    fn build(root: &Path, commit: String, filter: Option<&str>) -> Result<Self> {
        let mut args = vec!["bench", "--workspace", "--exclude", "xtask", "--bench", "*"];
        args.extend(["--all-features", "--locked", "--no-run"]);
        print_command_info("cargo", &args);
        args.push("--message-format=json-render-diagnostics");
        let built = Command::new("cargo")
            .args(&args)
            .current_dir(root)
            // Its own: one folder for two versions gives the same program for both.
            .env("CARGO_TARGET_DIR", root.join("target"))
            .envs(PROFILE)
            .stderr(Stdio::inherit())
            .output()?;
        ensure!(
            built.status.success(),
            "the benches of {commit} do not build"
        );
        let mut benches = Vec::new();
        for program in programs(&String::from_utf8_lossy(&built.stdout)) {
            let mut list = Command::new(&program);
            list.args(["--bench", "--list"]).args(filter);
            let names = output(&mut list)?;
            let names = names
                .lines()
                .filter_map(|line| line.strip_suffix(": benchmark"));
            benches.extend(names.map(|name| (name.to_owned(), program.clone())));
        }
        Ok(Self { commit, benches })
    }

    /// Runs the bench `name`, `None` when this version has none of that name.
    fn take(&self, name: &str, results: &Path) -> Result<Option<Taken>> {
        let Some((_, program)) = self.benches.iter().find(|(own, _)| own == name) else {
            return Ok(None);
        };
        remove(results)?;
        let mut run = Command::new(program);
        run.args(["--bench", "--noplot", "--sample-size", "20"])
            .args(["--warm-up-time", "0.3", "--measurement-time", "0.7"])
            .arg(exactly(&[name]))
            .env("CRITERION_HOME", results);
        output(&mut run)?;
        let taken = read_results(results)?.into_iter();
        let mut own = taken.filter(|(taken, _)| taken == name);
        Ok(own.next().map(|(_, taken)| taken))
    }
}

/// What a run found.
#[derive(Default)]
struct Report {
    /// The benches both versions have.
    changes: Vec<Change>,
    /// The benches the former version has not, and what they measure.
    new: Vec<(String, Taken)>,
}

impl Report {
    /// Runs each bench of `now` on both versions, telling each as it comes.
    fn of(former: &Version, now: &Version, results: &Path) -> Result<Self> {
        let mut report = Self::default();
        for (name, _) in &now.benches {
            // One after the other: the machine's own pace moves more than the code does.
            let before = former.take(name, results)?;
            let taken = now.take(name, results)?;
            let Some(taken) = taken else {
                print_error(&format!("`{name}` left no result"));
                continue;
            };
            let Some(before) = before else {
                println!("  {name:<74} {taken:>10}");
                report.new.push((name.clone(), taken));
                continue;
            };
            let mut change = Change {
                name: name.clone(),
                before,
                now: taken,
            };
            for _ in 0..AGAIN {
                if change.verdict() == Verdict::Same {
                    break;
                }
                let (again, taken) = (former.take(name, results)?, now.take(name, results)?);
                change.before = again.map_or(change.before, |again| change.before.best_of(again));
                change.now = taken.map_or(change.now, |taken| change.now.best_of(taken));
            }
            println!("{}", line(&change));
            report.changes.push(change);
        }
        Ok(report)
    }

    /// Prints what moved, the largest first.
    fn print(&self) {
        let told = |verdict| {
            let moved = self
                .changes
                .iter()
                .filter(|change| change.verdict() == verdict);
            let mut moved: Vec<_> = moved.collect();
            moved.sort_by(|one, other| other.ratio().total_cmp(&one.ratio()));
            moved
        };
        let (slower, faster) = (told(Verdict::Slower), told(Verdict::Faster));
        for (title, changes) in [("Slower", &slower), ("Faster", &faster)] {
            if !changes.is_empty() {
                println!("\n{title}");
            }
            for change in changes {
                println!("{}", line(change));
            }
        }
        let same = self.changes.len() - slower.len() - faster.len();
        println!(
            "\n{} slower, {} faster, {same} the same, {} new",
            slower.len(),
            faster.len(),
            self.new.len()
        );
    }
}

/// Runs the benches whose name matches `filter`, on the code of `against` and on the working tree's.
///
/// Prints what moved from one to the other, and records both for the change `record` names, if any.
///
/// # Errors
///
/// Fails when `record` does not say what the change is, when a version does not build, when a bench does not run, or when a
/// file cannot be read or written; a slower bench is no failure.
pub fn run(filter: Option<&str>, against: &str, record: Option<&str>) -> Result<()> {
    // Before the minutes the rest takes.
    let change = record.map(change_name).transpose()?;
    // Read as it runs: a binary built in another checkout would name that one.
    let manifest = std::env::var("CARGO_MANIFEST_DIR").context("run it as `cargo xtask bench`")?;
    let root = Path::new(&manifest)
        .parent()
        .context("xtask lies in the repository")?;
    let commit = |rev: &str| git(root, &["rev-parse", "--short", "--verify", rev]);
    let former = commit(&format!("{against}^{{commit}}"))?;
    let mut now = commit("HEAD")?;
    let changed = git(
        root,
        &["status", "--porcelain", "--", "crates", "Cargo.lock"],
    )?;
    if !changed.is_empty() {
        now += " + changes";
    }
    let former = build_former(root, former, filter)?;
    let now = Version::build(root, now, filter)?;
    ensure!(
        !now.benches.is_empty(),
        "no bench has a name matching {filter:?}"
    );

    println!("\n{} against {}\n", now.commit, former.commit);
    let report = Report::of(&former, &now, &root.join(FOLDER).join("results"))?;
    report.print();
    if let Some(change) = change {
        let here = here(change)?;
        let line = |commit: &str, name: &str, taken: Taken| Measure {
            commit: commit.to_owned(),
            name: name.to_owned(),
            taken,
            ..here.clone()
        };
        let before = report
            .changes
            .iter()
            .map(|change| line(&former.commit, &change.name, change.before));
        let after = report
            .changes
            .iter()
            .map(|change| line(&now.commit, &change.name, change.now));
        let new = report
            .new
            .iter()
            .map(|(name, taken)| line(&now.commit, name, *taken));
        let lines: Vec<_> = before.chain(after).chain(new).collect();
        append(&root.join(MEASURES), &lines)?;
        print_success(&format!("{} measures added to {MEASURES}", lines.len()));
    }
    Ok(())
}

/// Builds the code of `commit` with the benches of the working tree, or with its own where those do not build.
///
/// A bench's program holds engine code too: with other benches beside it, the
/// same engine is compiled otherwise and runs up to a third slower or faster.
fn build_former(root: &Path, commit: String, filter: Option<&str>) -> Result<Version> {
    let folder = extract(root, &commit)?;
    for entry in std::fs::read_dir(root.join("crates"))? {
        let own = entry?.path();
        let benches = own.join("benches");
        let Some(name) = own.file_name().filter(|_| benches.exists()) else {
            continue;
        };
        let former = folder.join("crates").join(name);
        if former.exists() {
            copy(&benches, &former.join("benches"))?;
            // It names the benches that run without the test harness.
            copy(&own.join("Cargo.toml"), &former.join("Cargo.toml"))?;
        }
    }
    Version::build(&folder, commit.clone(), filter).or_else(|error| {
        print_error(&format!("{error}: it runs its own, whose times say less"));
        remove(&folder)?;
        Version::build(&extract(root, &commit)?, commit, filter)
    })
}

/// Extracts the code of `commit` in a folder of its own, unless it is there, and returns the folder.
///
/// The folders of other commits are deleted: each holds a build of the engine.
fn extract(root: &Path, commit: &str) -> Result<PathBuf> {
    let formers = root.join(FOLDER).join("against");
    let folder = formers.join(commit);
    if folder.join("Cargo.toml").exists() {
        return Ok(folder);
    }
    remove(&formers)?;
    // Under another name until it is whole: a run may be stopped halfway.
    let partial = formers.join("partial");
    std::fs::create_dir_all(&partial)?;
    let mut write = Command::new("git");
    write.args(["archive", "--format=tar", "-o"]);
    output(
        write
            .arg(formers.join("code.tar"))
            .arg(commit)
            .current_dir(root),
    )?;
    // By a relative path: GNU tar takes what comes before a `:` for a host. Without the
    // files' times, the commit's own: cargo would find what it built since up to date.
    let mut read = Command::new("tar");
    output(read.args(["-xmf", "../code.tar"]).current_dir(&partial))?;
    std::fs::remove_file(formers.join("code.tar"))?;
    std::fs::rename(&partial, &folder)?;
    Ok(folder)
}

/// Returns the bench programs named by cargo's JSON `messages`.
fn programs(messages: &str) -> Vec<PathBuf> {
    let messages = messages
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok());
    let program = |message: serde_json::Value| {
        let is_bench = message["target"]["kind"][0] == "bench";
        let program = message["executable"].as_str().filter(|_| is_bench);
        program.map(PathBuf::from)
    };
    messages.filter_map(program).collect()
}

/// Returns what every measure taken now says of the machine and the day.
fn here(change: String) -> Result<Measure> {
    let cpu = if cfg!(windows) {
        let key = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        output(Command::new("reg").args(["query", key, "/v", "ProcessorNameString"]))?
    } else if cfg!(target_os = "macos") {
        output(Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]))?
    } else {
        std::fs::read_to_string("/proc/cpuinfo").context("reading /proc/cpuinfo")?
    };
    Ok(Measure {
        change,
        commit: String::new(),
        date: date_of(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()),
        cpu: cpu_name(&cpu).unwrap_or_else(|| "unknown".to_owned()),
        build: BUILD.to_owned(),
        source: "cargo xtask bench".to_owned(),
        name: String::new(),
        taken: Taken::Kib(0.0),
    })
}

/// Copies the file or the folder `from` as `to`.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let copying = || format!("copying {}", from.display());
    if from.is_dir() {
        std::fs::create_dir_all(to).with_context(copying)?;
        for entry in std::fs::read_dir(from).with_context(copying)? {
            let entry = entry.with_context(copying)?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    // Written now, for cargo to see it changed.
    let bytes = std::fs::read(from).with_context(copying)?;
    if std::fs::read(to).ok().as_ref() != Some(&bytes) {
        std::fs::write(to, bytes).with_context(copying)?;
    }
    Ok(())
}

/// Deletes `folder` and what it holds, if it is there.
fn remove(folder: &Path) -> Result<()> {
    if folder.exists() {
        std::fs::remove_dir_all(folder)
            .with_context(|| format!("emptying {}", folder.display()))?;
    }
    Ok(())
}

/// Returns what git answers in `root`, trimmed.
fn git(root: &Path, args: &[&str]) -> Result<String> {
    let said = output(Command::new("git").args(args).current_dir(root))?;
    Ok(said.trim().to_owned())
}

/// Returns what `command` prints.
fn output(command: &mut Command) -> Result<String> {
    let output = command.output();
    let output = output.with_context(|| format!("running {command:?}"))?;
    let said = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), "{command:?} failed:\n{said}");
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Returns a change as one line of the report.
fn line(change: &Change) -> String {
    let percent = (change.ratio() - 1.0) * 100.0;
    let (name, before, now) = (&change.name, change.before, change.now);
    format!("  {name:<74} {before:>10} -> {now:>10} {percent:+5.0} %")
}
