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

//! How a smoke run ended.

use std::time::Duration;

/// The engine's last words, logged once everything is shut down.
const LAST_WORDS: &str = "Engine shutdown complete.";

/// The way an application's run came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// It exited before it was asked to close.
    Early {
        /// Its exit code, if it has one.
        code: Option<i32>,
        /// How long it ran.
        after: Duration,
    },
    /// It was asked to close and did not.
    Hung {
        /// How long it was waited for.
        waited: Duration,
    },
    /// It closed when asked.
    Closed {
        /// Its exit code, if it has one.
        code: Option<i32>,
    },
    /// It showed no window to close, so it was ended by force.
    NoWindow,
    /// It was ended by force, the platform offering no polite close: its
    /// shutdown is unchecked.
    Killed,
}

impl Ending {
    /// Tells in one sentence why the run that wrote `log` failed, if it did.
    pub fn failure(&self, log: &str) -> Option<String> {
        match *self {
            Self::Early { code, after } => Some(format!(
                "exited early, after {:.0} s, with {}",
                after.as_secs_f64(),
                code_name(code)
            )),
            Self::Hung { waited } => Some(format!(
                "hang at shutdown: still running {:.0} s after it was asked to close",
                waited.as_secs_f64()
            )),
            Self::NoWindow => Some("no window to close at the end of the run".to_owned()),
            Self::Closed { code: Some(0) } => (!log.contains(LAST_WORDS))
                .then(|| format!("closed without logging \"{LAST_WORDS}\"")),
            Self::Closed { code } => Some(format!("crash at shutdown: {}", code_name(code))),
            Self::Killed => None,
        }
    }
}

/// Names an exit code, or its absence.
fn code_name(code: Option<i32>) -> String {
    code.map_or_else(
        || "no exit code".to_owned(),
        |code| format!("exit code {code}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log that ends with the engine's last words.
    const SHUT_DOWN: &str = "\
[INFO] khora_sdk::engine: Engine starting
[INFO] khora_sdk::engine: Engine shutdown complete.
";

    /// A log cut before the engine's last words.
    const CUT_SHORT: &str = "[INFO] khora_sdk::engine: Engine starting\n";

    /// The reason `ending` failed after `log`, which it must have.
    fn failure(ending: Ending, log: &str) -> String {
        ending
            .failure(log)
            .unwrap_or_else(|| panic!("{ending:?} is a failure"))
    }

    #[test]
    fn a_run_that_exits_early_fails_whatever_its_code() {
        let after = Duration::from_secs(12);
        for code in [0, 101] {
            let why = failure(
                Ending::Early {
                    code: Some(code),
                    after,
                },
                SHUT_DOWN,
            );
            assert!(why.contains("exited early"), "{why}");
            assert!(why.contains(&code.to_string()), "{why}");
            assert!(why.contains("12"), "{why}");
        }
        let why = failure(Ending::Early { code: None, after }, CUT_SHORT);
        assert!(why.contains("exited early"), "{why}");
    }

    #[test]
    fn a_run_that_does_not_close_hangs_at_shutdown() {
        let waited = Duration::from_secs(30);
        let why = failure(Ending::Hung { waited }, SHUT_DOWN);
        assert!(why.contains("hang at shutdown"), "{why}");
    }

    #[test]
    fn a_run_without_a_window_to_close_fails() {
        let why = failure(Ending::NoWindow, SHUT_DOWN);
        assert!(why.contains("no window"), "{why}");
    }

    #[test]
    fn a_close_with_another_code_than_zero_fails() {
        let why = failure(Ending::Closed { code: Some(101) }, SHUT_DOWN);
        assert!(why.contains("101"), "{why}");
        let why = failure(Ending::Closed { code: None }, SHUT_DOWN);
        assert!(why.contains("crash"), "{why}");
    }

    #[test]
    fn a_close_the_engine_did_not_finish_fails() {
        let why = failure(Ending::Closed { code: Some(0) }, CUT_SHORT);
        assert!(why.contains("Engine shutdown complete."), "{why}");
    }

    #[test]
    fn a_close_the_engine_finished_does_not_fail() {
        assert_eq!(Ending::Closed { code: Some(0) }.failure(SHUT_DOWN), None);
    }

    #[test]
    fn a_run_ended_by_force_does_not_fail() {
        assert_eq!(Ending::Killed.failure(CUT_SHORT), None);
    }
}
