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

//! The text a run of the gate ends with.

use super::runner::{GateReport, Outcome};

/// Returns the plain text of a gate's report: its steps, its unstable tests, its result.
pub fn summary(report: &GateReport, total_seconds: f64) -> String {
    let width = report.steps.iter().map(|step| step.name.len()).max();
    let width = width.unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    for step in &report.steps {
        let seconds = step.seconds;
        let status = match &step.outcome {
            Outcome::Passed => format!("{seconds:.1}s"),
            Outcome::AlreadyPassed => {
                format!("already passed on this tree (it took {seconds:.1}s)")
            }
            Outcome::Failed(reason) => format!("failed after {seconds:.1}s: {reason}"),
            Outcome::NotRun => "not run".to_owned(),
        };
        lines.push(format!("  {:<width$}  {status}", step.name));
    }

    let mut unstable = report
        .steps
        .iter()
        .flat_map(|step| &step.unstable)
        .peekable();
    if unstable.peek().is_some() {
        lines.push("\nUnstable tests, each worth an issue:".to_owned());
    }
    for test in unstable {
        lines.push(format!(
            "  {} {}: failed under load, passed {}/{} alone",
            test.id.binary, test.id.name, test.passed_alone, test.runs_alone
        ));
    }

    let failed = report
        .steps
        .iter()
        .find(|step| matches!(step.outcome, Outcome::Failed(_)));
    lines.push(match failed {
        Some(step) => format!("\nGate failed at {} after {total_seconds:.0}s", step.name),
        None => format!("\nGate passed in {total_seconds:.0}s"),
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::runner::{Outcome, StepReport};
    use crate::gate::test_report::TestId;
    use crate::gate::unstable::UnstableTest;

    fn step(name: &'static str, id: &'static str, outcome: Outcome, seconds: f64) -> StepReport {
        StepReport {
            name,
            id,
            outcome,
            seconds,
            unstable: Vec::new(),
        }
    }

    fn unstable(binary: &str, name: &str) -> UnstableTest {
        UnstableTest {
            id: TestId {
                binary: binary.to_owned(),
                name: name.to_owned(),
            },
            passed_alone: 3,
            runs_alone: 3,
            failure: "timed out".to_owned(),
        }
    }

    /// Returns the lines of the summary of `steps`, trimmed, the blank ones left out.
    fn lines(steps: Vec<StepReport>, total_seconds: f64) -> Vec<String> {
        summary(&GateReport { steps }, total_seconds)
            .lines()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect()
    }

    /// Returns where the line equal to `text` is.
    fn position(lines: &[String], text: &str) -> usize {
        lines
            .iter()
            .position(|line| line == text)
            .unwrap_or_else(|| panic!("no line `{text}` in {lines:#?}"))
    }

    #[test]
    fn each_step_has_its_line_with_how_it_ended() {
        let lines = lines(
            vec![
                step("Format", "format", Outcome::AlreadyPassed, 0.0),
                step("Clippy", "clippy", Outcome::Passed, 47.0),
                step("Tests", "tests", Outcome::Failed("a::b".to_owned()), 63.0),
                step("Doc tests", "doc-tests", Outcome::NotRun, 0.0),
            ],
            110.0,
        );

        for (at, (name, status)) in [
            ("Format", "already passed on this tree"),
            ("Clippy", "47"),
            ("Tests", "failed"),
            ("Doc tests", "not run"),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                lines[at].contains(name) && lines[at].contains(status),
                "line {at} should say `{name}` and `{status}`: {lines:#?}"
            );
        }
        assert!(
            !lines[1].contains("passed on this tree"),
            "a step that ran is not told as skipped: {lines:#?}"
        );
    }

    #[test]
    fn a_passed_gate_ends_with_its_total_time() {
        let lines = lines(vec![step("Format", "format", Outcome::Passed, 2.0)], 75.0);

        assert_eq!(lines.last().map(String::as_str), Some("Gate passed in 75s"));
    }

    #[test]
    fn a_failed_gate_ends_with_the_step_that_failed_and_the_total_time() {
        let lines = lines(
            vec![
                step("Format", "format", Outcome::Passed, 2.0),
                step("Clippy", "clippy", Outcome::Failed("x".to_owned()), 40.0),
                step("Docs", "docs", Outcome::NotRun, 0.0),
            ],
            42.0,
        );

        assert_eq!(
            lines.last().map(String::as_str),
            Some("Gate failed at Clippy after 42s")
        );
    }

    #[test]
    fn unstable_tests_are_listed_under_a_heading_whatever_became_of_their_step() {
        let mut skipped = step("Tests", "tests", Outcome::AlreadyPassed, 0.0);
        skipped.unstable = vec![unstable("flaky", "a::b"), unstable("flaky", "a::c")];
        let mut failed = step(
            "Bench smoke tests",
            "bench-smoke-tests",
            Outcome::Failed("d".to_owned()),
            5.0,
        );
        failed.unstable = vec![unstable("other::it", "e")];

        let lines = lines(vec![skipped, failed], 5.0);

        let found = [
            "flaky a::b: failed under load, passed 3/3 alone",
            "flaky a::c: failed under load, passed 3/3 alone",
            "other::it e: failed under load, passed 3/3 alone",
        ]
        .map(|text| position(&lines, text));
        assert!(
            found[0] > 2,
            "a heading stands between the two steps and the tests: {lines:#?}"
        );
        assert!(
            found.iter().all(|&at| at < lines.len() - 1),
            "the result comes last: {lines:#?}"
        );
    }

    #[test]
    fn a_gate_without_unstable_tests_speaks_of_none() {
        let lines = lines(vec![step("Format", "format", Outcome::Passed, 2.0)], 2.0);

        assert_eq!(
            lines.len(),
            2,
            "one line for the step, one for the result: {lines:#?}"
        );
    }

    #[test]
    fn the_summary_holds_no_colour_code() {
        let mut passed = step("Tests", "tests", Outcome::Passed, 2.0);
        passed.unstable = vec![unstable("flaky", "a")];
        let failed = step("Docs", "docs", Outcome::Failed("x".to_owned()), 1.0);

        let text = summary(
            &GateReport {
                steps: vec![passed, failed],
            },
            3.0,
        );

        assert!(!text.contains('\u{1b}'), "{text:?}");
    }
}
