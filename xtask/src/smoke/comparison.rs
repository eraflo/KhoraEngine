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

//! A run's messages held against the lines known of its application.

use super::known_line::KnownLine;
use super::message::Message;

/// What sets a run's messages apart from the known lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// The messages no known line matches, each occurrence, in order.
    pub unknown: Vec<Message>,
    /// The known lines met more than their `at_most`, with their count.
    pub too_many: Vec<(KnownLine, usize)>,
    /// The known lines never met, those met only `sometimes` left out.
    pub missing: Vec<KnownLine>,
}

impl Comparison {
    /// Compares `messages` to `known`, each counted for the first line it matches.
    pub fn of(messages: &[Message], known: &[KnownLine]) -> Self {
        let mut counts = vec![0; known.len()];
        let mut comparison = Self::default();
        for message in messages {
            match known.iter().position(|line| line.matches(message)) {
                Some(index) => counts[index] += 1,
                None => comparison.unknown.push(message.clone()),
            }
        }
        for (line, count) in known.iter().zip(counts) {
            if line.at_most.is_some_and(|limit| count > limit) {
                comparison.too_many.push((line.clone(), count));
            } else if count == 0 && !line.sometimes {
                comparison.missing.push(line.clone());
            }
        }
        comparison
    }

    /// Tells whether the run logged nothing unknown and no line too many times.
    ///
    /// A missing line does not make a run unclean.
    pub fn is_clean(&self) -> bool {
        self.unknown.is_empty() && self.too_many.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::super::message::Level;
    use super::*;

    /// A warning of `app` saying `text`.
    fn warning(text: &str) -> Message {
        Message {
            level: Level::Warn,
            target: "app".to_owned(),
            text: text.to_owned(),
        }
    }

    /// The known warning of `app` saying `text`, any number of times.
    fn known(text: &str) -> KnownLine {
        KnownLine {
            line: format!("WARN app: {text}"),
            why: "a test".to_owned(),
            at_most: None,
            sometimes: false,
        }
    }

    #[test]
    fn a_run_logging_only_known_lines_is_clean() {
        let comparison = Comparison::of(
            &[warning("a 1"), warning("b"), warning("a 2")],
            &[known("a *"), known("b")],
        );
        assert_eq!(comparison, Comparison::default());
        assert!(comparison.is_clean());
    }

    #[test]
    fn every_occurrence_of_an_unknown_message_is_kept() {
        let comparison = Comparison::of(
            &[warning("new"), warning("a"), warning("new")],
            &[known("a")],
        );
        assert_eq!(comparison.unknown, [warning("new"), warning("new")]);
        assert!(!comparison.is_clean());
    }

    #[test]
    fn a_line_met_more_than_its_limit_is_told_with_its_count() {
        let twice = KnownLine {
            at_most: Some(2),
            ..known("a *")
        };
        let run = [warning("a 1"), warning("a 2"), warning("a 3")];

        let at_the_limit = Comparison::of(&run[..2], std::slice::from_ref(&twice));
        assert!(at_the_limit.is_clean(), "{at_the_limit:?}");

        let over = Comparison::of(&run, std::slice::from_ref(&twice));
        assert_eq!(over.too_many, [(twice, 3)]);
        assert_eq!(over.unknown, []);
        assert!(!over.is_clean());
    }

    #[test]
    fn a_message_counts_for_the_first_line_it_matches() {
        let once = KnownLine {
            at_most: Some(1),
            ..known("a *")
        };
        let run = [warning("a 1"), warning("a 2")];

        let general_first = Comparison::of(&run, &[known("*"), once.clone()]);
        assert_eq!(general_first.too_many, []);
        assert_eq!(general_first.missing, std::slice::from_ref(&once));

        let general_last = Comparison::of(&run, &[once.clone(), known("*")]);
        assert_eq!(general_last.too_many, [(once, 2)]);
        assert_eq!(general_last.missing, [known("*")]);
    }

    #[test]
    fn a_line_never_met_is_missing_unless_it_is_met_sometimes() {
        let sometimes = KnownLine {
            sometimes: true,
            ..known("b")
        };
        let comparison = Comparison::of(&[], &[known("a"), sometimes]);
        assert_eq!(comparison.missing, [known("a")]);
        assert!(comparison.is_clean());
    }
}
