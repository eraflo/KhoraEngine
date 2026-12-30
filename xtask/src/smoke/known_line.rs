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

//! One line of the reference: a message known and accepted.

use serde::Deserialize;

use super::message::{Level, Message};

/// A message a run is known to log, and why it is accepted.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownLine {
    /// The message as it is displayed, `*` standing for any run of characters.
    pub line: String,
    /// Why it is accepted.
    pub why: String,
    /// How many times one run may log it; `None` for any number.
    #[serde(default)]
    pub at_most: Option<usize>,
    /// Whether a run may go without it.
    #[serde(default)]
    pub sometimes: bool,
}

impl KnownLine {
    /// Tells whether this line is the whole of `message` as displayed.
    ///
    /// Every character but `*` is literal, and case matters. No line matches
    /// a panic.
    pub fn matches(&self, message: &Message) -> bool {
        message.level != Level::Panic
            && matches_pattern(self.line.as_bytes(), message.to_string().as_bytes())
    }
}

/// Tells whether `pattern`, `*` standing for any run of bytes, is the whole of `text`.
fn matches_pattern(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    // The last star met, and where the text it stands for ends.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if pattern.get(p) == Some(&b'*') {
            star = Some((p, t));
            p += 1;
        } else if pattern.get(p) == Some(&text[t]) {
            p += 1;
            t += 1;
        } else if let Some((at, end)) = star {
            star = Some((at, end + 1));
            p = at + 1;
            t = end + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|byte| *byte == b'*')
}

#[cfg(test)]
mod tests {
    use super::super::message::Level;
    use super::*;

    /// Tells whether the pattern `line` matches a warning of `app` saying `text`.
    fn matches(line: &str, text: &str) -> bool {
        matches_at(Level::Warn, line, text)
    }

    /// Tells whether the pattern `line` matches a message of `level` saying `text`.
    fn matches_at(level: Level, line: &str, text: &str) -> bool {
        let known = KnownLine {
            line: line.to_owned(),
            why: "a test".to_owned(),
            at_most: None,
            sometimes: false,
        };
        known.matches(&Message {
            level,
            target: if level == Level::Panic { "" } else { "app" }.to_owned(),
            text: text.to_owned(),
        })
    }

    #[test]
    fn a_line_matches_the_whole_message_only() {
        assert!(matches("WARN app: slow frame", "slow frame"));
        assert!(!matches("WARN app: slow", "slow frame"));
        assert!(!matches("app: slow frame", "slow frame"));
        assert!(!matches("slow frame", "slow frame"));
        assert!(!matches("ERROR app: slow frame", "slow frame"));
        assert!(!matches("WARN app: Slow frame", "slow frame"));
    }

    #[test]
    fn a_star_stands_for_any_run_of_characters() {
        assert!(matches("WARN app: slow (*ms).", "slow (26.28ms)."));
        assert!(matches("WARN app: slow (*ms).", "slow (ms)."));
        assert!(!matches("WARN app: slow (*ms).", "slow (26.28s)."));
        assert!(matches("*", "anything"));
        assert!(matches("WARN app: *", ""));
        assert!(matches("WARN * — *é", "a — b — caché"));
        // The first place a piece fits is not always the right one.
        assert!(matches("WARN app: *ab*abc", "ab abab abc"));
        assert!(!matches("WARN app: ab*ab", "ab"));
    }

    #[test]
    fn every_character_but_the_star_is_literal() {
        assert!(matches("WARN app: [a.b] (c)? \\d+", "[a.b] (c)? \\d+"));
        assert!(!matches("WARN app: [a.b] (c)?", "[axb] (c)?"));
        assert!(!matches("WARN app: a?", "ab"));
        assert!(!matches("WARN app: [ab]", "a"));
    }

    #[test]
    fn a_line_of_many_stars_is_answered_at_once() {
        let line = format!("WARN app: {}b", "*a".repeat(60));
        assert!(!matches(&line, &"a".repeat(4000)));
        assert!(matches(&line, &format!("{}b", "a".repeat(4000))));
    }

    #[test]
    fn no_line_matches_a_panic() {
        assert!(!matches_at(Level::Panic, "*", "it broke"));
        assert!(!matches_at(Level::Panic, "PANIC *", "it broke"));
        assert!(!matches_at(Level::Panic, "PANIC it broke", "it broke"));
    }
}
