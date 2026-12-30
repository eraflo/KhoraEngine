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

//! How a run's frames went, read from the engine's decision journal.

use std::time::Duration;

use serde::Deserialize;

/// The critical paths of a run's frames, summed up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameTimes {
    /// How many frames ran.
    pub count: u64,
    /// How many of them lasted longer than their target.
    pub over_target: u64,
    /// Their mean.
    pub mean: Duration,
    /// The longest of them.
    pub worst: Duration,
}

impl FrameTimes {
    /// Sums up the epochs of the decision journal `json`; `None` without a frame.
    ///
    /// # Errors
    ///
    /// When `json` is not a decision journal.
    pub fn from_journal(json: &str) -> anyhow::Result<Option<Self>> {
        let journal: Journal = serde_json::from_str(json)?;
        let frames = || journal.epochs.iter().map(|epoch| &epoch.frames);
        let count: u64 = frames().map(|run| run.count).sum();
        if count == 0 {
            return Ok(None);
        }
        let total: f64 = frames()
            .map(|run| run.mean.as_secs_f64() * run.count as f64)
            .sum();
        Ok(Some(Self {
            count,
            over_target: frames().map(|run| run.over_target).sum(),
            mean: Duration::try_from_secs_f64(total / count as f64)?,
            worst: frames().map(|run| run.worst).max().unwrap_or_default(),
        }))
    }
}

/// What is read of the engine's decision journal.
#[derive(Deserialize)]
struct Journal {
    epochs: Vec<Epoch>,
}

/// One decision of the engine, with the frames run since the one before.
#[derive(Deserialize)]
struct Epoch {
    frames: EpochFrames,
}

/// How the frames of one epoch went.
#[derive(Deserialize)]
struct EpochFrames {
    count: u64,
    over_target: u64,
    worst: Duration,
    mean: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_of_several_epochs_is_summed_up() {
        let json = r#"{
            "agents": ["Render", "Physics"],
            "epochs": [
                {
                    "target": {"secs": 0, "nanos": 16666666},
                    "reasons": ["start"],
                    "frames": {
                        "count": 1, "over_target": 0,
                        "worst": {"secs": 0, "nanos": 10000000},
                        "mean": {"secs": 0, "nanos": 10000000}
                    }
                },
                {
                    "frames": {
                        "count": 3, "over_target": 1,
                        "worst": {"secs": 1, "nanos": 500},
                        "mean": {"secs": 0, "nanos": 2000000}
                    },
                    "waves": [[0], [1]]
                },
                {
                    "frames": {
                        "count": 0, "over_target": 0,
                        "worst": {"secs": 0, "nanos": 0},
                        "mean": {"secs": 0, "nanos": 0}
                    }
                }
            ]
        }"#;
        assert_eq!(
            FrameTimes::from_journal(json).expect("the journal reads"),
            Some(FrameTimes {
                count: 4,
                over_target: 1,
                mean: Duration::from_millis(4),
                worst: Duration::new(1, 500),
            })
        );
    }

    #[test]
    fn a_journal_without_a_frame_gives_none() {
        let no_frame = r#"{"agents":[],"epochs":[{"frames":{"count":0,"over_target":0,
            "worst":{"secs":0,"nanos":0},"mean":{"secs":0,"nanos":0}}}]}"#;
        for json in [r#"{"agents":[],"epochs":[]}"#, no_frame] {
            assert_eq!(
                FrameTimes::from_journal(json).expect("the journal reads"),
                None
            );
        }
    }

    #[test]
    fn a_malformed_journal_is_an_error() {
        for json in [
            "",
            r#"{"agents":[],"epochs":["#,
            r#"{"agents":[],"epochs":[{"frames":{"count":"nine"}}]}"#,
        ] {
            assert!(FrameTimes::from_journal(json).is_err(), "{json}");
        }
    }
}
