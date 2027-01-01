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

//! Runs the gate's steps, skipping those that already passed on the same tree.

use std::time::Instant;

use super::receipt::{Receipt, Receipts};
use super::step::Step;
use super::test_report::{read_test_report, rerun_filter, TestId, TestResult};
use super::tree_state::TreeState;
use super::unstable::{judge, UnstableTest, Verdict, MAX_FAILURES, RERUNS};

/// The exit code nextest gives when tests ran and some failed.
const TESTS_FAILED: i32 = 100;

/// What the gate asks of the machine it runs on.
pub trait Host {
    /// Reads the state of the tree as it stands.
    ///
    /// # Errors
    ///
    /// Fails when the tree cannot be read.
    fn state(&mut self) -> anyhow::Result<TreeState>;

    /// Runs a step to its end and returns its exit code.
    ///
    /// # Errors
    ///
    /// Fails when the command cannot be started.
    fn run(&mut self, step: &Step) -> anyhow::Result<i32>;

    /// Takes the test report the last [`run`](Host::run) wrote, `None` if it wrote none.
    fn take_test_report(&mut self) -> Option<String>;
}

/// How a step ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It ran and passed.
    Passed,
    /// It passed on this very tree in a former run, and did not run.
    AlreadyPassed,
    /// It failed, for this reason.
    Failed(String),
    /// A step before it failed.
    NotRun,
}

/// One step's part of a gate's report.
#[derive(Clone, Debug, PartialEq)]
pub struct StepReport {
    /// What the summary calls the step.
    pub name: &'static str,
    /// The step's stable key.
    pub id: &'static str,
    /// How it ended.
    pub outcome: Outcome,
    /// How long it ran.
    pub seconds: f64,
    /// The tests that failed under load and passed alone.
    pub unstable: Vec<UnstableTest>,
}

/// What a run of the gate did, one entry per step, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct GateReport {
    /// The steps' reports.
    pub steps: Vec<StepReport>,
}

impl GateReport {
    /// Tells whether every step passed, in this run or a former one.
    pub fn passed(&self) -> bool {
        self.steps
            .iter()
            .all(|step| matches!(step.outcome, Outcome::Passed | Outcome::AlreadyPassed))
    }
}

/// Runs `steps` in order through `host`, up to the first that fails.
///
/// A step whose receipt matches the files it reads is skipped, unless `fresh`.
/// Writes a receipt for each step that passes while those files stood still,
/// and deletes the one of each step it runs.
pub fn run_gate(
    host: &mut dyn Host,
    steps: &[Step],
    receipts: &Receipts,
    fresh: bool,
) -> GateReport {
    let mut reports: Vec<StepReport> = Vec::new();
    let mut state = host.state().ok();
    let mut failed = false;
    for step in steps {
        let report = |outcome, seconds, unstable| StepReport {
            name: step.name,
            id: step.id,
            outcome,
            seconds,
            unstable,
        };
        if failed {
            reports.push(report(Outcome::NotRun, 0.0, Vec::new()));
            continue;
        }
        let fingerprint = state.as_ref().map(|state| state.fingerprint(step));
        let receipt = receipts.read(step.id);
        if let Some(receipt) =
            receipt.filter(|receipt| !fresh && Some(&receipt.fingerprint) == fingerprint.as_ref())
        {
            reports.push(report(
                Outcome::AlreadyPassed,
                receipt.seconds,
                receipt.unstable,
            ));
            continue;
        }

        let start = Instant::now();
        // Forgotten before the step runs: a gate killed in the middle of it
        // leaves no proof that it passed.
        let (outcome, unstable) = match receipts.forget(step.id) {
            Err(error) if receipts.read(step.id).is_some() => {
                let reason = format!("cannot delete its receipt: {error:#}");
                (Outcome::Failed(reason), Vec::new())
            }
            _ => run_step(host, step),
        };
        let seconds = start.elapsed().as_secs_f64();
        if outcome == Outcome::Passed {
            let after = host.state().ok();
            let stood_still = after.as_ref().map(|state| state.fingerprint(step)) == fingerprint;
            if let Some(fingerprint) = fingerprint.filter(|_| stood_still) {
                // Best effort: without it, the step only runs again.
                let _ = receipts.write(
                    step.id,
                    &Receipt {
                        fingerprint,
                        seconds,
                        unstable: unstable.clone(),
                    },
                );
            }
            state = after;
        } else {
            // Once more: a receipt locked a moment ago would outlive the failure.
            let _ = receipts.forget(step.id);
            failed = true;
        }
        reports.push(report(outcome, seconds, unstable));
    }
    GateReport { steps: reports }
}

/// Tells whether the gate ignores its receipts: when `asked`, or when `ci` (the `CI` variable) is on.
pub fn runs_fresh(asked: bool, ci: Option<&str>) -> bool {
    asked || !matches!(ci, None | Some("" | "0" | "false"))
}

/// Runs `step`, its few failed tests once more alone, and returns how it ended
/// with the tests found unstable.
fn run_step(host: &mut dyn Host, step: &Step) -> (Outcome, Vec<UnstableTest>) {
    let failed = |reason: String| (Outcome::Failed(reason), Vec::new());
    let code = match host.run(step) {
        Ok(0) => return (Outcome::Passed, Vec::new()),
        Ok(code) => code,
        Err(error) => return failed(format!("cannot run: {error:#}")),
    };
    if code != TESTS_FAILED || !step.reruns_failed_tests {
        return failed(format!("exit code {code}"));
    }
    let failures: Vec<TestResult> = reported(host)
        .into_iter()
        .filter(|result| result.failure.is_some())
        .collect();
    match failures.len() {
        0 => return failed("tests failed, and the report names none".to_owned()),
        MAX_FAILURES.. => return failed(format!("{} tests failed", failures.len())),
        _ => {}
    }

    let ids: Vec<TestId> = failures.iter().map(|failure| failure.id.clone()).collect();
    let reruns = match host.run(&rerun_alone(step, &ids)) {
        Ok(_) => reported(host),
        Err(_) => Vec::new(),
    };
    match judge(&failures, &reruns) {
        Verdict::Unstable(unstable) => (Outcome::Passed, unstable),
        Verdict::Failing { failing, unstable } => {
            let names: Vec<String> = failing
                .iter()
                .map(|test| format!("{} {}", test.binary, test.name))
                .collect();
            let reason = format!("did not pass alone either: {}", names.join(", "));
            (Outcome::Failed(reason), unstable)
        }
    }
}

/// Returns `step` running only `tests`, one at a time, each [`RERUNS`] times.
fn rerun_alone(step: &Step, tests: &[TestId]) -> Step {
    let mut rerun = step.clone();
    rerun.args.extend([
        "--no-fail-fast".to_owned(),
        "--test-threads".to_owned(),
        "1".to_owned(),
        "--stress-count".to_owned(),
        RERUNS.to_string(),
        "-E".to_owned(),
        rerun_filter(tests),
    ]);
    rerun
}

/// Returns the results of the last run, none when its report is absent or cannot be read.
fn reported(host: &mut dyn Host) -> Vec<TestResult> {
    host.take_test_report()
        .and_then(|report| read_test_report(&report).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(outcomes: &[Outcome]) -> GateReport {
        let steps = outcomes
            .iter()
            .map(|outcome| StepReport {
                name: "Step",
                id: "step",
                outcome: outcome.clone(),
                seconds: 1.0,
                unstable: Vec::new(),
            })
            .collect();
        GateReport { steps }
    }

    #[test]
    fn a_gate_passed_when_each_step_passed_in_this_run_or_a_former_one() {
        assert!(report(&[Outcome::Passed, Outcome::AlreadyPassed]).passed());
    }

    #[test]
    fn a_gate_with_a_step_failed_or_not_run_did_not_pass() {
        assert!(!report(&[Outcome::Passed, Outcome::Failed("exit code 1".to_owned())]).passed());
        assert!(!report(&[Outcome::Passed, Outcome::NotRun]).passed());
    }

    #[test]
    fn a_gate_runs_fresh_when_asked() {
        assert!(runs_fresh(true, None));
        assert!(runs_fresh(true, Some("false")));
    }

    #[test]
    fn a_gate_runs_fresh_when_the_ci_variable_is_on() {
        for on in ["true", "1"] {
            assert!(runs_fresh(false, Some(on)), "CI={on}");
        }
    }

    #[test]
    fn a_gate_reads_its_receipts_when_the_ci_variable_is_off() {
        for off in [None, Some(""), Some("0"), Some("false")] {
            assert!(!runs_fresh(false, off), "CI: {off:?}");
        }
    }
}
