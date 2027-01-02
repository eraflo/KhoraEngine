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

//! A dual-output logger that captures log entries for the editor console
//! while also printing to stderr for development.

use khora_sdk::editor_ui::{LogEntry, LogLevel};
use std::sync::{Arc, Mutex};

/// Maximum number of log entries kept in memory.
const MAX_LOG_ENTRIES: usize = 2048;

/// Targets whose DEBUG/TRACE output is suppressed to avoid log flooding.
const NOISY_TARGETS: &[&str] = &["naga", "wgpu_core", "wgpu_hal"];

/// A `log::Log` implementation that stores entries in a shared buffer
/// and also writes to stderr.
pub struct EditorLogCapture {
    entries: Arc<Mutex<Vec<Arc<LogEntry>>>>,
}

impl EditorLogCapture {
    /// Creates a new capture logger.
    ///
    /// Returns the logger and a handle to the shared entry buffer.
    /// The handle should be used by the editor state to read log entries.
    pub fn new() -> (Self, Arc<Mutex<Vec<Arc<LogEntry>>>>) {
        let entries = Arc::new(Mutex::new(Vec::new()));
        let handle = Arc::clone(&entries);
        (Self { entries }, handle)
    }
}

impl log::Log for EditorLogCapture {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        // Suppress debug/trace from noisy GPU-related crates.
        if metadata.level() > log::Level::Info {
            let target = metadata.target();
            for prefix in NOISY_TARGETS {
                if target.starts_with(prefix) {
                    return false;
                }
            }
        }
        metadata.level() <= log::Level::Debug
    }

    #[expect(
        clippy::print_stderr,
        reason = "the engine's log sink: a `log::Log` that called `log::*` would recurse"
    )]
    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        // stderr directly: a `log::Log` that called `log::*` would recurse.
        eprintln!(
            "[{}] {}: {}",
            record.level(),
            record.target(),
            record.args()
        );

        let entry = LogEntry {
            level: match record.level() {
                log::Level::Error => LogLevel::Error,
                log::Level::Warn => LogLevel::Warn,
                log::Level::Info => LogLevel::Info,
                log::Level::Debug => LogLevel::Debug,
                log::Level::Trace => LogLevel::Trace,
            },
            message: record.args().to_string(),
            target: record.target().to_string(),
            time: wall_clock_hms(),
        };

        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() >= MAX_LOG_ENTRIES {
                // Drop oldest quarter when full.
                let drain_count = MAX_LOG_ENTRIES / 4;
                entries.drain(..drain_count);
            }
            entries.push(Arc::new(entry));
        }
    }

    fn flush(&self) {}
}

/// Returns the current wall-clock time of day as `HH:MM:SS` (UTC).
///
/// Derived straight from the system clock rather than pulling in a date-time
/// crate: the console only ever needs the time of day, and the engine has no
/// other use for calendar handling.
fn wall_clock_hms() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day = secs % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

#[cfg(test)]
mod tests {
    use super::wall_clock_hms;

    /// The console aligns its time column by character count, so the format has
    /// to be fixed-width — and it must never roll past a real clock reading.
    #[test]
    fn wall_clock_is_fixed_width_and_in_range() {
        let s = wall_clock_hms();
        assert_eq!(s.len(), 8, "HH:MM:SS is always 8 chars: {s}");

        let parts: Vec<u32> = s.split(':').map(|p| p.parse().unwrap()).collect();
        assert_eq!(parts.len(), 3);
        assert!(parts[0] < 24, "hours out of range: {s}");
        assert!(parts[1] < 60, "minutes out of range: {s}");
        assert!(parts[2] < 60, "seconds out of range: {s}");
    }
}
