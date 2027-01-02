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

//! One measure of a bench, as a line of `benchmarks/measures.jsonl` holds it.

use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

/// What a bench measured, in the unit it was measured in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Taken {
    /// A time in microseconds: its low bound, its middle and its high bound.
    Us([f64; 3]),
    /// A memory size in KiB, known without bounds.
    Kib(f64),
}

impl Taken {
    /// Returns the lowest value the measure may be; a memory size is its own.
    pub fn low(&self) -> f64 {
        match self {
            Self::Us([low, ..]) => *low,
            Self::Kib(size) => *size,
        }
    }

    /// Returns the value to compare the measure by.
    pub fn middle(&self) -> f64 {
        match self {
            Self::Us([_, middle, _]) => *middle,
            Self::Kib(size) => *size,
        }
    }

    /// Returns the highest value the measure may be; a memory size is its own.
    pub fn high(&self) -> f64 {
        match self {
            Self::Us([.., high]) => *high,
            Self::Kib(size) => *size,
        }
    }

    /// Returns whichever of the two has the lower middle: noise only ever adds.
    pub fn best_of(self, other: Self) -> Self {
        if other.middle() < self.middle() {
            other
        } else {
            self
        }
    }
}

impl fmt::Display for Taken {
    /// Writes the middle in the unit that reads best.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let middle = self.middle();
        let (value, unit) = match self {
            Self::Us(_) if middle < 1.0 => (middle * 1e3, "ns"),
            Self::Us(_) if middle < 1e3 => (middle, "µs"),
            Self::Us(_) => (middle / 1e3, "ms"),
            Self::Kib(_) if middle < 1024.0 => (middle, "KiB"),
            Self::Kib(_) => (middle / 1024.0, "MiB"),
        };
        f.pad(&format!("{value:.1} {unit}"))
    }
}

/// One line of `benchmarks/measures.jsonl`.
///
/// `taken` is written as `"us": [low, middle, high]` or as `"kib": n`, beside
/// the other fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    /// The change it was recorded for, as [`change_name`] accepts it.
    pub change: String,
    /// The commit it was taken at.
    pub commit: String,
    /// The day it was taken, `YYYY-MM-DD`.
    pub date: String,
    /// The processor it was taken on.
    pub cpu: String,
    /// The build profile it was taken with.
    pub build: String,
    /// The program that ran it.
    pub source: String,
    /// The bench's full name.
    pub name: String,
    /// The value measured.
    #[serde(flatten)]
    pub taken: Taken,
}

/// Returns `name` trimmed, when it says by itself what the change is: the subject of its commit.
///
/// # Errors
///
/// Fails under three words: the number of a plan's step means nothing once the plan is deleted,
/// and the next plan uses it again.
pub fn change_name(name: &str) -> Result<String> {
    ensure!(
        name.split_whitespace().count() >= 3,
        "`{name}` does not say what the change is: record it under the subject of its commit"
    );
    Ok(name.trim().to_owned())
}

/// Adds `measures` at the end of the file `path`, one line each, and creates the file when absent.
///
/// The lines already there are left as they are, and the first added starts a
/// line of its own.
///
/// # Errors
///
/// Fails when the file cannot be read or written, and on a value that is not
/// finite, naming its bench: nothing is added then.
pub fn append(path: &Path, measures: &[Measure]) -> Result<()> {
    let mut lines = String::new();
    for measure in measures {
        let taken = measure.taken;
        let finite = [taken.low(), taken.middle(), taken.high()]
            .iter()
            .all(|value| value.is_finite());
        ensure!(finite, "`{}` measured {taken:?}", measure.name);
        lines += &serde_json::to_string(measure)?;
        lines.push('\n');
    }
    let there = match std::fs::read(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        read => read.with_context(|| format!("reading {}", path.display()))?,
    };
    if !matches!(there.last(), None | Some(b'\n')) {
        lines.insert(0, '\n');
    }
    let file = OpenOptions::new().create(true).append(true).open(path);
    file.and_then(|mut file| file.write_all(lines.as_bytes()))
        .with_context(|| format!("writing {}", path.display()))
}
