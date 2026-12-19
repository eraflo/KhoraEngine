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

//! [`LivenessConfig`]: how long a copy nothing names sleeps before it is freed.

/// How long a copy nothing names sleeps before it is freed, and how many go a run.
///
/// A runtime resource; the eviction reads the default when the runtime holds
/// none. A copy is freed once it has been dormant at least
/// `min_dormant_runs` maintenance runs **and** `max_dormant_seconds` of real
/// time, oldest first, at most `frees_per_run` a run. No budget enters it: a
/// copy goes by its own age, never because a device is full.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LivenessConfig {
    /// The maintenance runs a copy stays dormant before it may be freed. `2` by default.
    ///
    /// The floor that keeps a despawn undone within a few frames from remaking the copy.
    pub min_dormant_runs: u32,
    /// The seconds of real time a copy stays dormant before it may be freed. `30` by default.
    pub max_dormant_seconds: f64,
    /// The most copies freed in one maintenance run, every holder together. `16` by default.
    pub frees_per_run: usize,
}

impl Default for LivenessConfig {
    fn default() -> Self {
        Self {
            min_dormant_runs: 2,
            max_dormant_seconds: 30.0,
            frees_per_run: 16,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LivenessConfig;

    /// **By default a copy sleeps two runs and thirty seconds, and sixteen go a run.**
    #[test]
    fn the_default_sleeps_two_runs_and_thirty_seconds_and_frees_sixteen() {
        assert_eq!(
            LivenessConfig::default(),
            LivenessConfig {
                min_dormant_runs: 2,
                max_dormant_seconds: 30.0,
                frees_per_run: 16,
            }
        );
    }
}
