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

//! Tells a test that fails only under load from one that fails.

use serde::{Deserialize, Serialize};

use super::test_report::{TestId, TestResult};

/// How many times a failed test is run again, alone.
pub const RERUNS: u32 = 3;

/// The number of failures from which none is run again.
///
/// Nextest stops there too: the failures it names are then not all of them.
pub const MAX_FAILURES: usize = 20;

/// A test that failed among the others and passed every time alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnstableTest {
    /// The test.
    pub id: TestId,
    /// How many of its runs alone passed.
    pub passed_alone: u32,
    /// How many times it ran alone.
    pub runs_alone: u32,
    /// The text of its failure under load.
    pub failure: String,
}

/// What the failed tests of a step turn out to be once run again alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every failed test passed alone: the step passes.
    Unstable(Vec<UnstableTest>),
    /// At least one test fails alone too: the step fails.
    Failing {
        /// The tests that fail.
        failing: Vec<TestId>,
        /// The other tests, which passed alone.
        unstable: Vec<UnstableTest>,
    },
}

/// Judges the tests that `failed` under load by their `reruns` alone.
///
/// A test is unstable only with exactly [`RERUNS`] results, all passed.
pub fn judge(failed: &[TestResult], reruns: &[TestResult]) -> Verdict {
    let mut failing = Vec::new();
    let mut unstable = Vec::new();
    for test in failed {
        let runs: Vec<bool> = reruns
            .iter()
            .filter(|rerun| rerun.id == test.id)
            .map(|rerun| rerun.failure.is_none())
            .collect();
        if runs == [true; RERUNS as usize] {
            unstable.push(UnstableTest {
                id: test.id.clone(),
                passed_alone: RERUNS,
                runs_alone: RERUNS,
                failure: test.failure.clone().unwrap_or_default(),
            });
        } else {
            failing.push(test.id.clone());
        }
    }
    if failing.is_empty() {
        Verdict::Unstable(unstable)
    } else {
        Verdict::Failing { failing, unstable }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNDER_LOAD: &str = "timed out under load";

    fn id(binary: &str, name: &str) -> TestId {
        TestId {
            binary: binary.to_owned(),
            name: name.to_owned(),
        }
    }

    /// Returns one result per entry of `passes`, all of the test `id`.
    fn runs(id: &TestId, passes: &[bool]) -> Vec<TestResult> {
        passes
            .iter()
            .map(|&passed| TestResult {
                id: id.clone(),
                failure: (!passed).then(|| "failed alone".to_owned()),
            })
            .collect()
    }

    fn failed_under_load(id: &TestId) -> TestResult {
        TestResult {
            id: id.clone(),
            failure: Some(UNDER_LOAD.to_owned()),
        }
    }

    fn unstable(id: &TestId) -> UnstableTest {
        UnstableTest {
            id: id.clone(),
            passed_alone: 3,
            runs_alone: 3,
            failure: UNDER_LOAD.to_owned(),
        }
    }

    fn failing(id: &TestId) -> Verdict {
        Verdict::Failing {
            failing: vec![id.clone()],
            unstable: Vec::new(),
        }
    }

    #[test]
    fn a_test_that_passes_every_run_alone_is_unstable() {
        let test = id("flaky", "a");

        let verdict = judge(&[failed_under_load(&test)], &runs(&test, &[true; 3]));

        assert_eq!(verdict, Verdict::Unstable(vec![unstable(&test)]));
    }

    #[test]
    fn a_test_that_fails_one_run_alone_is_failing_whichever_run_it_is() {
        let test = id("flaky", "a");

        for passes in [
            [false, true, true],
            [true, false, true],
            [true, true, false],
        ] {
            let verdict = judge(&[failed_under_load(&test)], &runs(&test, &passes));

            assert_eq!(verdict, failing(&test), "{passes:?}");
        }
    }

    #[test]
    fn a_test_without_exactly_three_results_is_failing() {
        let test = id("flaky", "a");

        for count in [0, 1, 2, 4] {
            let verdict = judge(
                &[failed_under_load(&test)],
                &runs(&test, &vec![true; count]),
            );

            assert_eq!(verdict, failing(&test), "{count} runs, all passed");
        }
    }

    #[test]
    fn a_test_is_not_judged_by_the_runs_of_its_namesake_in_another_binary() {
        let test = id("flaky", "a");

        let verdict = judge(
            &[failed_under_load(&test)],
            &runs(&id("other", "a"), &[true; 3]),
        );

        assert_eq!(verdict, failing(&test));
    }

    #[test]
    fn a_mix_names_the_failing_and_the_unstable_tests_apart() {
        let steady = id("flaky", "a");
        let broken = id("flaky", "b");
        let absent = id("other", "c");
        let failed = [&steady, &broken, &absent].map(failed_under_load);
        let mut reruns = runs(&broken, &[true, false, true]);
        reruns.extend(runs(&steady, &[true; 3]));

        assert_eq!(
            judge(&failed, &reruns),
            Verdict::Failing {
                failing: vec![broken, absent],
                unstable: vec![unstable(&steady)],
            }
        );
    }
}
