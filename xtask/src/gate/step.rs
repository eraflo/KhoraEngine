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

//! The commands the gate runs, in order.

/// The options that make nextest write its report and run a failed test once.
const GATE_PROFILE: [&str; 4] = ["--profile", "gate", "--retries", "0"];

/// Which of the tree's files a step's result depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// Every file: the book, the agents' pages and the code.
    Everything,
    /// What cargo builds and its configuration, without the pages.
    Code,
    /// The engine's code, without the pages nor the build tool.
    Engine,
}

impl Reads {
    /// The folders of pages and records, which no build reads.
    const PAGES: [&'static str; 6] = [
        "docs/",
        ".agent/",
        ".github/",
        ".vscode/",
        "benchmarks/",
        "design-reference/",
    ];

    /// The build tool's folder, which the engine never reads.
    const BUILD_TOOL: &'static str = "xtask/";

    /// Tells whether the file at `path`, relative to the tree's root, counts.
    ///
    /// A file of no known sort counts.
    pub fn covers(self, path: &str) -> bool {
        let page = Self::PAGES.iter().any(|folder| path.starts_with(folder))
            || (path.ends_with(".md") && !path.contains('/'));
        match self {
            Self::Everything => true,
            Self::Code => !page,
            Self::Engine => !page && !path.starts_with(Self::BUILD_TOOL),
        }
    }
}

/// One command of the gate, run as `cargo <args>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The step's stable key, which names its receipt.
    pub id: &'static str,
    /// What the summary calls it.
    pub name: &'static str,
    /// The arguments given to cargo.
    pub args: Vec<String>,
    /// The variables set in the command's environment.
    pub envs: Vec<(String, String)>,
    /// The files its result depends on.
    pub reads: Reads,
    /// Whether its failed tests are run again alone before it fails.
    pub reruns_failed_tests: bool,
}

/// Returns the gate's steps, the fastest failure first: the commands CI checks the tree with.
///
/// They select the same packages, targets and features: Cargo keeps one build
/// per combination, so mixing flag sets recompiles the crates they touch. The
/// tests run with nextest's `gate` profile, which writes the report their
/// failures are read from, and are never retried in place.
pub fn gate_steps() -> Vec<Step> {
    let plain = |id, name, args: &[&str]| Step {
        id,
        name,
        args: args.iter().map(|&arg| arg.to_owned()).collect(),
        envs: Vec::new(),
        reads: Reads::Code,
        reruns_failed_tests: false,
    };
    let nextest = |id, name, args: &[&str]| Step {
        reads: Reads::Engine,
        reruns_failed_tests: true,
        ..plain(
            id,
            name,
            &[&["nextest", "run"], args, &GATE_PROFILE].concat(),
        )
    };
    vec![
        // Checks only: a gate never rewrites files.
        plain("format", "Format", &["fmt", "--all", "--", "--check"]),
        // Fail when a dependency changed without `cargo hakari generate` and
        // `cargo hakari manage-deps`: run them, and commit what they change.
        plain(
            "hakari-contents",
            "Hakari (workspace-hack contents)",
            &["hakari", "generate", "--diff"],
        ),
        plain(
            "hakari-dependencies",
            "Hakari (workspace-hack dependencies)",
            &["hakari", "manage-deps", "--dry-run"],
        ),
        plain(
            "clippy",
            "Clippy",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--all-features",
                "--",
                "-D",
                "warnings",
            ],
        ),
        Step {
            envs: vec![("RUSTDOCFLAGS".to_owned(), "-D warnings".to_owned())],
            ..plain(
                "docs",
                "Docs",
                &[
                    "doc",
                    "--workspace",
                    "--no-deps",
                    "--document-private-items",
                    "--all-features",
                    "--locked",
                ],
            )
        },
        // `xtask` is tested on its own: on Windows a running executable cannot
        // be overwritten, and the workspace build would relink `xtask.exe`
        // while it runs this gate.
        nextest(
            "tests",
            "Tests",
            &[
                "--workspace",
                "--exclude",
                "xtask",
                "--all-features",
                "--locked",
            ],
        ),
        // Named by `--bench *`: `--benches` would take every `bench = true`
        // target, libs and bins included, and run their tests twice. See the
        // book: contributing/setup.md, "Keeping `target/` in check".
        nextest(
            "bench-smoke-tests",
            "Bench smoke tests",
            &[
                "--workspace",
                "--exclude",
                "xtask",
                "--bench",
                "*",
                "--all-features",
                "--locked",
            ],
        ),
        Step {
            reads: Reads::Everything,
            ..nextest(
                "xtask-tests",
                "xtask tests",
                &["-p", "xtask", "--all-features", "--locked"],
            )
        },
        plain(
            "doc-tests",
            "Doc tests",
            &["test", "--workspace", "--doc", "--all-features", "--locked"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEXTEST_STEPS: [&str; 3] = ["tests", "bench-smoke-tests", "xtask-tests"];

    /// Returns `args` without the first occurrence of `pair`, or `None` when it has none.
    fn without_pair(args: &[String], pair: [&str; 2]) -> Option<Vec<String>> {
        let at = args.windows(2).position(|window| window == pair)?;
        let mut rest = args.to_vec();
        rest.drain(at..at + 2);
        Some(rest)
    }

    #[test]
    fn the_steps_run_from_the_fastest_failure_to_the_doc_tests() {
        let ids: Vec<&str> = gate_steps().iter().map(|step| step.id).collect();

        assert_eq!(
            ids,
            [
                "format",
                "hakari-contents",
                "hakari-dependencies",
                "clippy",
                "docs",
                "tests",
                "bench-smoke-tests",
                "xtask-tests",
                "doc-tests",
            ]
        );
    }

    #[test]
    fn only_the_nextest_steps_run_their_failed_tests_again() {
        let reruns: Vec<&str> = gate_steps()
            .iter()
            .filter(|step| step.reruns_failed_tests)
            .map(|step| step.id)
            .collect();

        assert_eq!(reruns, NEXTEST_STEPS);
    }

    #[test]
    fn only_the_nextest_steps_use_the_gate_profile_without_retries() {
        for step in gate_steps() {
            let profile = without_pair(&step.args, ["--profile", "gate"]).is_some();
            let no_retry = without_pair(&step.args, ["--retries", "0"]).is_some();
            let nextest = NEXTEST_STEPS.contains(&step.id);

            assert_eq!((profile, no_retry), (nextest, nextest), "{}", step.id);
        }
    }

    #[test]
    fn each_step_runs_the_command_ci_checks() {
        let expected: [(&str, &str); 9] = [
            ("format", "fmt --all -- --check"),
            ("hakari-contents", "hakari generate --diff"),
            ("hakari-dependencies", "hakari manage-deps --dry-run"),
            (
                "clippy",
                "clippy --workspace --all-targets --all-features -- -D warnings",
            ),
            (
                "docs",
                "doc --workspace --no-deps --document-private-items --all-features --locked",
            ),
            (
                "tests",
                "nextest run --workspace --exclude xtask --all-features --locked",
            ),
            (
                "bench-smoke-tests",
                "nextest run --workspace --exclude xtask --bench * --all-features --locked",
            ),
            (
                "xtask-tests",
                "nextest run -p xtask --all-features --locked",
            ),
            (
                "doc-tests",
                "test --workspace --doc --all-features --locked",
            ),
        ];

        let steps = gate_steps();
        assert_eq!(steps.len(), expected.len());
        for (step, (id, command)) in steps.iter().zip(expected) {
            // Where the options the gate adds stand among the others is free.
            let mut args = step.args.clone();
            if step.reruns_failed_tests {
                for pair in [["--profile", "gate"], ["--retries", "0"]] {
                    args = without_pair(&args, pair).expect("a nextest step holds the option");
                }
            }
            // `-D warnings` and every other option hold no space of their own.
            let words: Vec<&str> = command.split(' ').collect();
            assert_eq!(step.id, id);
            assert_eq!(args, words, "{id}");
        }
    }

    #[test]
    fn a_page_counts_for_the_build_tools_tests_alone() {
        for page in ["docs/src/index.md", ".agent/engine/RULES.md", "README.md"] {
            let readers: Vec<&str> = gate_steps()
                .iter()
                .filter(|step| step.reads.covers(page))
                .map(|step| step.id)
                .collect();

            assert_eq!(readers, ["xtask-tests"], "{page}");
        }
    }

    #[test]
    fn the_engines_tests_do_not_depend_on_the_build_tool() {
        let skipped: Vec<&str> = gate_steps()
            .iter()
            .filter(|step| !step.reads.covers("xtask/src/main.rs"))
            .map(|step| step.id)
            .collect();

        assert_eq!(skipped, ["tests", "bench-smoke-tests"]);
    }

    #[test]
    fn code_configuration_and_files_of_no_known_sort_count_for_every_step() {
        for file in [
            "crates/khora-core/src/lib.rs",
            "crates/khora-infra/README.md",
            "examples/sandbox/assets/scripts/door.ergon",
            "workspace-hack/Cargo.toml",
            ".config/nextest.toml",
            ".cargo/config.toml",
            "Cargo.lock",
            "clippy.toml",
            "something-new/file",
        ] {
            assert!(
                gate_steps().iter().all(|step| step.reads.covers(file)),
                "{file}"
            );
        }
    }

    #[test]
    fn only_the_docs_step_sets_a_variable() {
        for step in gate_steps() {
            let expected = if step.id == "docs" {
                vec![("RUSTDOCFLAGS".to_owned(), "-D warnings".to_owned())]
            } else {
                Vec::new()
            };

            assert_eq!(step.envs, expected, "{}", step.id);
        }
    }
}
