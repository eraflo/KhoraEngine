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

//! The warnings, errors and panics read out of an application's log.

use std::fmt;

/// What a graphics validation error holds, whatever its level.
const VALIDATION: [&str; 2] = ["Validation Error", "VUID-"];

/// What a panic's own message holds, and no logger writes.
const PANICKED: &str = "panicked at ";

/// How serious a [`Message`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// A warning.
    Warn,
    /// An error, or a graphics validation error logged at any lower level.
    Error,
    /// A panic, which no logger wrote.
    Panic,
}

/// One message of a log, its lines joined into one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// How serious it is.
    pub level: Level,
    /// The module that logged it; empty for a panic.
    pub target: String,
    /// Its lines, each trimmed, joined by one space.
    pub text: String,
}

impl fmt::Display for Message {
    /// Writes `WARN target: text`, `ERROR target: text` or `PANIC text`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Panic => return write!(f, "PANIC {}", self.text),
        };
        write!(f, "{level} {}: {}", self.target, self.text)
    }
}

/// Reads the warnings, errors and panics of `log`, in order.
///
/// Reads the sandbox's format (`[<time> WARN  target] text`) and the
/// editor's (`[WARN] target: text`). A line that is no header continues the
/// message above it. A graphics validation error is kept whatever its level.
pub fn watched_messages(log: &str) -> Vec<Message> {
    let mut entries: Vec<Entry> = Vec::new();
    for line in without_colours(log).lines() {
        if let Some(entry) = started_by(line) {
            entries.push(entry);
        } else if let Some(entry) = entries.last_mut() {
            entry.push(line);
        }
    }
    entries.into_iter().filter_map(Entry::watched).collect()
}

/// A message of a log, watched or not.
struct Entry {
    /// `None` below a warning.
    level: Option<Level>,
    target: String,
    text: String,
}

impl Entry {
    fn new(level: Option<Level>, target: &str, text: &str) -> Self {
        let mut entry = Self {
            level,
            target: target.to_owned(),
            text: String::new(),
        };
        entry.push(text);
        entry
    }

    /// Adds `line`, trimmed, to the text.
    fn push(&mut self, line: &str) {
        let line = line.trim();
        if !self.text.is_empty() && !line.is_empty() {
            self.text.push(' ');
        }
        self.text.push_str(line);
    }

    /// Returns the message when it is one to compare.
    fn watched(self) -> Option<Message> {
        // A panic another thread's line cut through may sit in any message.
        if self.level != Some(Level::Panic) && self.text.contains(PANICKED) {
            return Some(Message {
                level: Level::Panic,
                target: String::new(),
                text: self.text,
            });
        }
        let invalid = VALIDATION.iter().any(|mark| self.text.contains(mark));
        Some(Message {
            level: self.level.or(invalid.then_some(Level::Error))?,
            target: self.target,
            text: self.text,
        })
    }
}

/// Returns `log` without its terminal colour codes (`ESC[…m`).
fn without_colours(log: &str) -> String {
    let mut pieces = log.split("\u{1b}[");
    let mut plain = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        plain.push_str(piece.split_once('m').map_or(piece, |(_, text)| text));
    }
    plain
}

/// Returns the entry `line` starts, `None` when it continues the one above.
fn started_by(line: &str) -> Option<Entry> {
    if !line.starts_with('[') && line.contains(PANICKED) {
        return Some(Entry::new(Some(Level::Panic), "", line));
    }
    let (head, rest) = line.strip_prefix('[')?.split_once(']')?;
    // The editor writes the target after the bracket, the sandbox inside it.
    let (level, target, text) = match *head.split_whitespace().collect::<Vec<_>>() {
        [level] => {
            let (target, text) = rest.strip_prefix(' ')?.split_once(": ")?;
            (level, target, text)
        }
        [_time, level, target] => (level, target, rest),
        _ => return None,
    };
    let level = match level {
        "WARN" => Some(Level::Warn),
        "ERROR" => Some(Level::Error),
        "INFO" | "DEBUG" | "TRACE" => None,
        _ => return None,
    };
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | ':' | '-');
    (!target.is_empty() && target.chars().all(is_path)).then(|| Entry::new(level, target, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message of `level` logged by `target`.
    fn message(level: Level, target: &str, text: &str) -> Message {
        Message {
            level,
            target: target.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_message_is_written_with_its_level_target_and_text() {
        let written = |level, target| message(level, target, "it broke").to_string();
        assert_eq!(
            written(Level::Warn, "khora_data::ecs"),
            "WARN khora_data::ecs: it broke"
        );
        assert_eq!(
            written(Level::Error, "khora_data::ecs"),
            "ERROR khora_data::ecs: it broke"
        );
        assert_eq!(written(Level::Panic, ""), "PANIC it broke");
    }

    #[test]
    fn a_sandbox_log_gives_its_warnings_and_errors_in_order() {
        let log = "\
[2026-12-30T16:04:26Z INFO  khora_sdk::engine] Engine starting
[2026-12-30T16:04:27Z WARN  khora_control::analysis] Heuristic: Frame time critically high (26.28ms). Forcing negotiation.
[2026-12-30T16:04:27Z DEBUG khora_control::analysis] all quiet
[2026-12-30T16:04:28Z TRACE khora_control::analysis] quieter
[2026-12-30T16:04:29Z ERROR sandbox] no such level: 'cave'
";
        assert_eq!(
            watched_messages(log),
            [
                message(
                    Level::Warn,
                    "khora_control::analysis",
                    "Heuristic: Frame time critically high (26.28ms). Forcing negotiation."
                ),
                message(Level::Error, "sandbox", "no such level: 'cave'"),
            ]
        );
    }

    #[test]
    fn an_editor_log_gives_its_warnings_and_errors_in_order() {
        let log = "\
[INFO] khora_infra::graphics::wgpu::backend: Attempting to initialize Vulkan backend...
[ERROR] wgpu_hal::vulkan::instance: GENERAL [Loader Message (0x0)]
[ERROR] wgpu_hal::vulkan::instance: \tobjects: (type: INSTANCE, hndl: 0x1eb58bbbed0, name: ?)
[WARN] khora_editor: the layout file is not readable: using the default
";
        assert_eq!(
            watched_messages(log),
            [
                message(
                    Level::Error,
                    "wgpu_hal::vulkan::instance",
                    "GENERAL [Loader Message (0x0)]"
                ),
                message(
                    Level::Error,
                    "wgpu_hal::vulkan::instance",
                    "objects: (type: INSTANCE, hndl: 0x1eb58bbbed0, name: ?)"
                ),
                message(
                    Level::Warn,
                    "khora_editor",
                    "the layout file is not readable: using the default"
                ),
            ]
        );
    }

    #[test]
    fn a_line_that_is_no_header_continues_the_message_above() {
        let log = "\
   Running `target/debug/khora-editor.exe`
[WARN] khora_io::asset: two problems
\t  the first: a path  \n\n[ WARNING-Shader ] the second
[Loader] khora_io::asset: the third
[INFO] khora_io::asset: a list
  ignored with the message it continues
[ERROR] khora_io::asset: the end
";
        assert_eq!(
            watched_messages(log),
            [
                message(
                    Level::Warn,
                    "khora_io::asset",
                    "two problems the first: a path [ WARNING-Shader ] the second \
                     [Loader] khora_io::asset: the third"
                ),
                message(Level::Error, "khora_io::asset", "the end"),
            ]
        );
    }

    #[test]
    fn a_panic_starts_a_message_whatever_is_above_it() {
        let log = "\
[INFO] khora_sdk::engine: Engine starting

thread 'main' panicked at crates/khora-data/src/ecs/world.rs:12:5:
index out of bounds
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
thread 'dcc' (4242) panicked at crates/khora-control/src/lib.rs:3:1:
poisoned
[WARN] khora_sdk::engine: a thread is gone
";
        assert_eq!(
            watched_messages(log),
            [
                message(
                    Level::Panic,
                    "",
                    "thread 'main' panicked at crates/khora-data/src/ecs/world.rs:12:5: \
                     index out of bounds note: run with `RUST_BACKTRACE=1` environment \
                     variable to display a backtrace"
                ),
                message(
                    Level::Panic,
                    "",
                    "thread 'dcc' (4242) panicked at crates/khora-control/src/lib.rs:3:1: poisoned"
                ),
                message(Level::Warn, "khora_sdk::engine", "a thread is gone"),
            ]
        );
    }

    #[test]
    fn a_coloured_log_gives_its_warnings_and_errors() {
        // What env_logger writes, even to a file, under `RUST_LOG_STYLE=always`
        // or `CLICOLOR_FORCE=1`.
        let log = "\
\x1b[90m[\x1b[0m2026-12-30T16:04:27Z \x1b[33mWARN \x1b[0m khora_io::asset\x1b[90m]\x1b[0m no material
\x1b[90m[\x1b[0m2026-12-30T16:04:27Z \x1b[1m\x1b[31mERROR\x1b[0m khora_data::ecs\x1b[90m]\x1b[0m broken
\x1b[90m[\x1b[0m2026-12-30T16:04:28Z \x1b[32mINFO \x1b[0m khora_sdk::engine\x1b[90m]\x1b[0m Engine shutdown complete.
";
        assert_eq!(
            watched_messages(log),
            [
                message(Level::Warn, "khora_io::asset", "no material"),
                message(Level::Error, "khora_data::ecs", "broken"),
            ]
        );
    }

    #[test]
    fn a_panic_whose_first_line_is_cut_by_a_log_line_is_still_a_panic() {
        // std writes a panic of more than 512 bytes piece by piece and without
        // stderr's lock: another thread's log line lands between two pieces.
        let editor = "\
thread 'worker' ([INFO] khora_control::analysis: calm
4242) panicked at crates/khora-io/src/asset/mod.rs:3:1:
the asset is broken
";
        let sandbox = "\
thread 'worker' ([2026-12-30T16:04:27Z INFO  khora_control::analysis] calm
4242) panicked at crates/khora-io/src/asset/mod.rs:3:1:
the asset is broken
";
        for log in [editor, sandbox] {
            let messages = watched_messages(log);
            assert!(
                messages.iter().any(|message| message.level == Level::Panic),
                "no panic among {messages:?} in:\n{log}"
            );
        }
    }

    #[test]
    fn a_validation_error_is_watched_whatever_its_level() {
        let log = "\
[INFO] wgpu_hal::vulkan::instance: VALIDATION
\tValidation Error: [ x ] the image is not bound
[2026-12-30T16:04:27Z DEBUG wgpu_hal::vulkan::instance] see VUID-vkCmdDraw-None-02699
[TRACE] wgpu_hal::vulkan::instance: VUID-vkQueueSubmit-00001
[WARN] wgpu_hal::vulkan::instance: VUID-vkCmdDraw-None-02699
[INFO] wgpu_hal::vulkan::instance: validation layers are on
";
        let target = "wgpu_hal::vulkan::instance";
        assert_eq!(
            watched_messages(log),
            [
                message(
                    Level::Error,
                    target,
                    "VALIDATION Validation Error: [ x ] the image is not bound"
                ),
                message(Level::Error, target, "see VUID-vkCmdDraw-None-02699"),
                message(Level::Error, target, "VUID-vkQueueSubmit-00001"),
                message(Level::Warn, target, "VUID-vkCmdDraw-None-02699"),
            ]
        );
    }

    #[test]
    fn a_log_with_windows_line_ends_reads_the_same() {
        let log = "\
[WARN] khora_io::asset: a problem
\tand its detail

[2026-12-30T16:04:27Z ERROR khora_data::ecs] another
";
        let expected = [
            message(Level::Warn, "khora_io::asset", "a problem and its detail"),
            message(Level::Error, "khora_data::ecs", "another"),
        ];
        assert_eq!(watched_messages(&log.replace('\n', "\r\n")), expected);
    }

    #[test]
    fn an_empty_log_gives_no_message() {
        assert_eq!(watched_messages(""), []);
    }
}
