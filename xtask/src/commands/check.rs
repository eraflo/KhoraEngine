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

//! `cargo xtask check`: checks what changed since the last commit, in one command.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime};

use anyhow::{ensure, Context, Result};
use xtask::check::{note_passed, shorten, test_summary, Changes};
use xtask::gate::{gate_steps, git_files};
use xtask::lint::{repo_root, walk_files};

use super::lint_file;
use crate::term::*;

/// Where each tool's whole output is kept, under the repository.
const LOGS: &str = "target/check";

/// How many lines of a failed tool's output are shown.
const SHOWN_LINES: usize = 80;

/// The trees whose new files git is told of: some checks read only what it tracks.
const TOLD_TO_GIT: [&str; 6] = [
    "crates",
    "examples",
    "xtask",
    "docs/src",
    ".agent",
    "benchmarks",
];

/// Has nextest print the failures at the end, and the summary.
const ONLY_FAILURES: [&str; 10] = [
    // A package may hold no test.
    "--no-tests=pass",
    "--no-fail-fast",
    "--cargo-quiet",
    "--hide-progress-bar",
    "--status-level",
    "none",
    "--final-status-level",
    "fail",
    "--failure-output",
    "final",
];

/// Formats the code, then checks what changed: conventions, clippy, docs and tests.
///
/// Clippy reads the whole workspace, since a change breaks the crates above it;
/// the docs and the tests are those of the changed packages, and the tests of
/// `xtask`, which read every crate; no test runs when `no_tests`. Tells git of
/// the new files. Prints a line per check, and
/// the start of a failed one's output, kept whole in `target/check/`.
///
/// # Errors
///
/// Fails when a check fails, a tool cannot run, or `xtask` itself was formatted.
pub fn run(no_tests: bool) -> Result<()> {
    let root = repo_root();
    fs::create_dir_all(root.join(LOGS))?;
    let checker = Checker { root: root.clone() };

    let tool = root.join("xtask");
    let written = last_written(&tool);
    checker.run("format", "cargo", &["fmt", "--all"], &[])?;
    ensure!(
        last_written(&tool) == written,
        "xtask itself was formatted, and cannot be built again while it runs: run the check again"
    );
    let began = SystemTime::now();
    tell_git_of_new_files(&checker)?;

    let changes = changes(&root)?;
    if changes == Changes::default() {
        println!("nothing changed since the last commit");
        return Ok(());
    }
    let packages: Vec<&str> = changes.packages.iter().map(String::as_str).collect();
    println!("{BOLD}changed{RESET} {}", packages.join(", "));

    let files: Vec<PathBuf> = changes
        .rust_files
        .iter()
        .map(|file| root.join(file))
        .collect();
    let conventions = lint_file::run(&files) == lint_file::CLEAN;
    if !conventions {
        print_error("conventions");
    }

    let selected: Vec<&str> = packages
        .iter()
        .flat_map(|package| ["-p", package])
        .collect();
    if changes.code {
        // The gate's own commands: what passes here is not built again there.
        let clippy = gate_command("clippy");
        let clippy: Vec<&str> = clippy.iter().map(String::as_str).collect();
        checker.run(
            "clippy",
            "cargo",
            &[&clippy[..1], &["--quiet"], &clippy[1..]].concat(),
            &[],
        )?;
        if !selected.is_empty() {
            let docs = [
                &["doc", "--quiet", "--no-deps", "--document-private-items"],
                &["--all-features"][..],
                &selected[..],
            ]
            .concat();
            checker.run("docs", "cargo", &docs, &[("RUSTDOCFLAGS", "-D warnings")])?;
        }
    }
    if !no_tests {
        // xtask apart: built with the engine it gets other features, and cargo
        // would replace the program that runs this.
        let mut engine = packages.clone();
        engine.retain(|package| *package != "xtask");
        for (name, tested) in [("xtask tests", vec!["xtask"]), ("tests", engine)] {
            if tested.is_empty() {
                continue;
            }
            let selected: Vec<&str> = tested.iter().flat_map(|package| ["-p", package]).collect();
            let tests = [
                &["nextest", "run", "--all-features"][..],
                &ONLY_FAILURES,
                &selected,
            ]
            .concat();
            checker.run(name, "cargo", &tests, &[])?;
        }
    }
    ensure!(conventions, "the changed files break a convention");
    if !no_tests {
        note_passed(&root, began)?;
    }
    Ok(())
}

/// Runs the tools in the repository, and keeps their logs.
struct Checker {
    root: PathBuf,
}

impl Checker {
    /// Runs `program`, prints how the check `name` went, and keeps its output.
    fn run(&self, name: &str, program: &str, args: &[&str], envs: &[(&str, &str)]) -> Result<()> {
        let start = Instant::now();
        let output = Command::new(program)
            .args(args)
            .envs(envs.iter().copied())
            .current_dir(&self.root)
            .output()
            .with_context(|| format!("cannot run {program}"))?;
        let seconds = start.elapsed().as_secs_f64();
        let text = [output.stdout, output.stderr]
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .concat();
        let log = format!("{LOGS}/{}.log", name.replace(' ', "-"));
        fs::write(self.root.join(&log), &text)?;
        let found = test_summary(&text).map_or(String::new(), |summary| format!(", {summary}"));
        if output.status.success() {
            println!("{GREEN}ok{RESET} {name} {seconds:.0} s{found}");
            return Ok(());
        }
        println!("{}", shorten(&text, SHOWN_LINES));
        anyhow::bail!("{name} failed after {seconds:.0} s{found}; whole output in {log}")
    }
}

/// Returns when a file of `folder` was written last.
fn last_written(folder: &Path) -> Option<SystemTime> {
    let files = walk_files(folder).into_iter();
    files
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .max()
}

/// Has git track the new files of the trees some checks read only through it, their text unstaged.
fn tell_git_of_new_files(checker: &Checker) -> Result<()> {
    let mut new = git_files(&checker.root, &["--others"])?;
    new.retain(|file| {
        TOLD_TO_GIT
            .iter()
            .any(|folder| Path::new(file).starts_with(folder))
    });
    if new.is_empty() {
        return Ok(());
    }
    // By a file: a command line does not hold every path.
    let list = format!("{LOGS}/new-files.txt");
    fs::write(checker.root.join(&list), new.join("\0"))?;
    let from = format!("--pathspec-from-file={list}");
    let add = [
        "--literal-pathspecs",
        "add",
        "--intent-to-add",
        "--pathspec-file-nul",
        &from,
    ];
    checker.run("new files", "git", &add, &[])
}

/// Returns the arguments of the gate's step `id`.
fn gate_command(id: &str) -> Vec<String> {
    let step = gate_steps().into_iter().find(|step| step.id == id);
    step.map(|step| step.args).unwrap_or_default()
}

/// Lists what differs from the last commit, the new files included.
fn changes(root: &Path) -> Result<Changes> {
    let output = Command::new("git")
        // A rename is a file gone from one place and come to another.
        .args(["diff", "--name-only", "--no-renames", "-z", "HEAD"])
        .current_dir(root)
        .output()
        .context("cannot run git")?;
    ensure!(output.status.success(), "git diff failed");
    let mut paths: Vec<String> = String::from_utf8(output.stdout)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect();
    paths.extend(git_files(root, &["--others"])?);
    Ok(Changes::of(&paths, |path| root.join(path).exists()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder, deleted when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = format!("khora-check-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).expect("make the scratch folder");
            Self(folder)
        }

        fn write(&self, file: &str, text: &str) {
            let path = self.0.join(file);
            fs::create_dir_all(path.parent().expect("a file has a folder")).expect("make it");
            fs::write(path, text).expect("write the file");
        }

        /// Runs git in the folder, which holds a repository of its own.
        fn git(&self, args: &[&str]) {
            let output = Command::new("git")
                .current_dir(&self.0)
                .args(["-c", "user.name=Check Test", "-c", "user.email=check@test"])
                .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
                .args(["-c", "core.hooksPath=no-hooks"])
                .args(args)
                .output()
                .expect("run git");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "git {args:?}: {error}");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_moved_to_another_crate_touches_both() {
        let tree = Scratch::new("moved-file");
        tree.git(&["init", "--quiet"]);
        tree.write("crates/a/src/moved.rs", "pub fn moved() {}\n");
        tree.write("crates/b/src/lib.rs", "pub mod moved;\n");
        tree.git(&["add", "--all"]);
        tree.git(&["commit", "--quiet", "--message", "base"]);
        let [from, to] =
            ["a", "b"].map(|krate| tree.0.join(format!("crates/{krate}/src/moved.rs")));
        fs::rename(from, to).expect("move the file");
        tree.git(&["add", "--intent-to-add", "--", "crates"]);

        let changes = changes(&tree.0).expect("git lists the changes");

        let packages: Vec<&str> = changes.packages.iter().map(String::as_str).collect();
        assert_eq!(packages, ["a", "b"]);
    }

    #[test]
    fn git_is_told_of_the_new_files_and_of_nothing_else() {
        let tree = Scratch::new("told");
        tree.git(&["init", "--quiet"]);
        tree.write("crates/a/src/gone.rs", "fn gone() {}\n");
        tree.git(&["add", "--all"]);
        tree.git(&["commit", "--quiet", "--message", "base"]);
        fs::remove_file(tree.0.join("crates/a/src/gone.rs")).expect("delete the file");
        tree.write("crates/a/src/new [1].rs", "fn new() {}\n");
        tree.write("notes.txt", "mine\n");
        fs::create_dir_all(tree.0.join(LOGS)).expect("make the logs' folder");
        let checker = Checker {
            root: tree.0.clone(),
        };

        tell_git_of_new_files(&checker).expect("git is told");

        let tracked = git_files(&tree.0, &["--cached"]).expect("git lists the files");
        assert_eq!(tracked, ["crates/a/src/gone.rs", "crates/a/src/new [1].rs"]);
    }

    #[test]
    fn a_package_without_a_test_passes() {
        let tree = Scratch::new("no-test");
        let manifest = "[package]\nname = \"untested\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
                        [[bin]]\nname = \"untested\"\npath = \"main.rs\"\ntest = false\n";
        tree.write("Cargo.toml", manifest);
        tree.write("main.rs", "fn main() {}\n");
        fs::create_dir_all(tree.0.join(LOGS)).expect("make the logs' folder");
        let checker = Checker {
            root: tree.0.clone(),
        };

        let args = [&["nextest", "run", "--all-features"][..], &ONLY_FAILURES].concat();
        // Run by the gate, this test inherits its profile, unknown to the scratch package.
        let envs = [
            ("CARGO_TARGET_DIR", "target"),
            ("NEXTEST_PROFILE", "default"),
        ];
        let tested = checker.run("tests", "cargo", &args, &envs);

        assert!(tested.is_ok(), "as `examples/sandbox` is: {tested:?}");
    }
}
