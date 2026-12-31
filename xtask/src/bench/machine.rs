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

//! What a measure says of the machine and the day it was taken.

/// Returns the processor's name out of what the system says of it, runs of spaces made one.
///
/// `text` is the output of `reg query … /v ProcessorNameString` on Windows,
/// the content of `/proc/cpuinfo` on Linux, or the bare name `sysctl` prints
/// on macOS. Returns `None` when it holds no name.
pub fn cpu_name(text: &str) -> Option<String> {
    let one_spaced = |name: &str| name.split_whitespace().collect::<Vec<_>>().join(" ");
    let named = text.lines().find_map(|line| {
        if let Some((_, name)) = line.split_once("REG_SZ") {
            return line.contains("ProcessorNameString").then_some(name);
        }
        let (key, name) = line.split_once(':')?;
        (key.trim() == "model name").then_some(name)
    });
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let name = match (named, lines.next(), lines.next()) {
        (Some(name), ..) => name,
        (None, Some(only), None) => only,
        _ => return None,
    };
    Some(one_spaced(name)).filter(|name| !name.is_empty())
}

/// Returns the UTC day of a time given in seconds since 1970, as `YYYY-MM-DD`.
pub fn date_of(seconds_since_1970: u64) -> String {
    // Years counted from March, so that a leap day ends one: 146 097 days make 400 of them.
    let days = seconds_since_1970 / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    format!("{:04}-{month:02}-{day:02}", era * 400 + year + next)
}
