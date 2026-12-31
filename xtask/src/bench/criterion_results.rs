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

//! The reading of the results criterion leaves in its folder.

use std::path::Path;

use anyhow::{ensure, Context, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::measure::Taken;

/// What the name of a bench measured in bytes starts with.
const MEMORY: &str = "Memory, ";

/// Criterion's `benchmark.json`.
#[derive(Deserialize)]
struct Bench {
    full_id: String,
}

/// Criterion's `estimates.json`: the slope where the samples ran for growing counts.
#[derive(Deserialize)]
struct Estimates {
    slope: Option<Estimate>,
    mean: Option<Estimate>,
}

/// An estimate, in nanoseconds or in bytes.
#[derive(Deserialize)]
struct Estimate {
    point_estimate: f64,
    confidence_interval: Interval,
}

/// The bounds of an estimate.
#[derive(Deserialize)]
struct Interval {
    lower_bound: f64,
    upper_bound: f64,
}

/// Returns the last result of every bench under criterion's `folder`, with the bench's full name, sorted by name.
///
/// A bench whose name starts with `Memory, ` was measured in bytes and is
/// returned in KiB; any other in microseconds.
///
/// # Errors
///
/// Fails when a result cannot be read, naming its file, and when the folder
/// holds none.
pub fn read_results(folder: &Path) -> Result<Vec<(String, Taken)>> {
    let mut results = Vec::new();
    collect(folder, &mut results)?;
    ensure!(
        !results.is_empty(),
        "no bench left a result in {}",
        folder.display()
    );
    results.sort_by(|(one, _), (other, _)| one.cmp(other));
    Ok(results)
}

/// Adds to `results` those of `folder` and of every folder in it.
///
/// Only a folder named `new` holds the last run's: `base` holds the one before.
fn collect(folder: &Path, results: &mut Vec<(String, Taken)>) -> Result<()> {
    let bench = folder.join("benchmark.json");
    if folder.file_name().is_some_and(|name| name == "new") && bench.exists() {
        let name = read::<Bench>(&bench)?.full_id;
        let file = folder.join("estimates.json");
        let estimates: Estimates = read(&file)?;
        let estimate = estimates.slope.or(estimates.mean);
        let estimate = estimate.with_context(|| format!("no estimate in {}", file.display()))?;
        let Interval {
            lower_bound,
            upper_bound,
        } = estimate.confidence_interval;
        let taken = if name.starts_with(MEMORY) {
            Taken::Kib(estimate.point_estimate / 1024.0)
        } else {
            Taken::Us([lower_bound, estimate.point_estimate, upper_bound].map(|ns| ns / 1e3))
        };
        results.push((name, taken));
    }
    let reading = || format!("reading {}", folder.display());
    for entry in std::fs::read_dir(folder).with_context(reading)? {
        let path = entry.with_context(reading)?.path();
        if path.is_dir() {
            collect(&path, results)?;
        }
    }
    Ok(())
}

/// Reads the JSON file `path`.
fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path);
    let text = text.with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))
}
