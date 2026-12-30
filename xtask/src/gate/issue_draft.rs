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

//! The issue an unstable test deserves, drafted for a person to publish.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::test_report::rerun_filter;
use super::unstable::UnstableTest;

/// How much of a test's name its draft's file name shows.
const SHOWN_NAME: usize = 80;

/// Where the test was seen to fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftContext {
    /// The commit the tree stood on.
    pub commit: String,
    /// The machine's description.
    pub host: String,
    /// Each private path with the placeholder that stands for it.
    pub private_paths: Vec<(String, String)>,
}

/// An issue ready to be read, then published by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueDraft {
    /// The issue's title.
    pub title: String,
    /// The issue's text, holding no private path.
    pub body: String,
    /// The file the draft goes to, one per test, valid on every system.
    pub file_name: String,
}

/// Drafts the issue of an unstable `test`, private paths replaced.
///
/// A path is replaced whatever its case and whichever slash it is written with.
pub fn draft_issue(test: &UnstableTest, context: &DraftContext) -> IssueDraft {
    let UnstableTest {
        id,
        passed_alone,
        runs_alone,
        failure,
    } = test;
    let body = format!(
        "`{binary}` `{name}` failed once under the gate's load, then passed {passed_alone} \
         of its {runs_alone} runs alone.\n\n\
         - Commit: {commit}\n\
         - Machine: {host}\n\
         - Alone: `cargo t -E '{filter}'`\n\n\
         Its failure under load:\n\n\
         ````text\n{failure}\n````\n",
        binary = id.binary,
        name = id.name,
        commit = context.commit,
        host = context.host,
        filter = rerun_filter(std::slice::from_ref(id)),
    );
    IssueDraft {
        title: format!("Flaky under load: {}", id.name),
        body: without_private_paths(&body, &context.private_paths),
        file_name: file_name(test),
    }
}

/// Returns the draft's file name: the start of the test's name, readable, then
/// a digest of its whole identity, which alone tells two tests apart.
fn file_name(test: &UnstableTest) -> String {
    let mut hasher = DefaultHasher::new();
    test.id.hash(&mut hasher);
    let shown: String = test
        .id
        .name
        .chars()
        .take(SHOWN_NAME)
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    format!("{shown}-{:016x}.md", hasher.finish())
}

/// Replaces each of `paths` in `text` by its placeholder, the longest path first.
fn without_private_paths(text: &str, paths: &[(String, String)]) -> String {
    let mut paths: Vec<&(String, String)> =
        paths.iter().filter(|(path, _)| !path.is_empty()).collect();
    paths.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
    let mut cleaned = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        let found = paths.iter().find_map(|(path, placeholder)| {
            let after = after_path(rest, path)?;
            Some((placeholder.as_str(), after))
        });
        if let Some((placeholder, after)) = found {
            cleaned.push_str(placeholder);
            rest = after;
        } else {
            cleaned.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    cleaned
}

/// Returns what follows `path` when `text` starts with it, whatever its case.
///
/// A separator matches `/`, `\\`, or the doubled `\\\\` of a debug print.
fn after_path<'a>(text: &'a str, path: &str) -> Option<&'a str> {
    const SEPARATORS: [char; 2] = ['/', '\\'];
    let mut rest = text;
    for expected in path.chars() {
        rest = if SEPARATORS.contains(&expected) {
            let after = rest.trim_start_matches(SEPARATORS);
            (after.len() < rest.len()).then_some(after)?
        } else {
            let found = rest.chars().next()?;
            found
                .to_lowercase()
                .eq(expected.to_lowercase())
                .then_some(&rest[found.len_utf8()..])?
        };
    }
    Some(rest)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::gate::test_report::TestId;

    fn test_failing_with(binary: &str, name: &str, failure: &str) -> UnstableTest {
        UnstableTest {
            id: TestId {
                binary: binary.to_owned(),
                name: name.to_owned(),
            },
            // Counts no other part of the draft holds, so that finding them
            // in the text means they were written.
            passed_alone: 41,
            runs_alone: 53,
            failure: failure.to_owned(),
        }
    }

    fn context() -> DraftContext {
        DraftContext {
            commit: "abcdef0".to_owned(),
            host: "windows x86_64".to_owned(),
            private_paths: vec![
                (
                    r"C:\Users\someone\repo".to_owned(),
                    "<repository>".to_owned(),
                ),
                (r"C:\Users\someone".to_owned(), "<home>".to_owned()),
            ],
        }
    }

    fn file_name(binary: &str, name: &str) -> String {
        draft_issue(&test_failing_with(binary, name, "x"), &context()).file_name
    }

    #[test]
    fn the_title_names_the_test() {
        let draft = draft_issue(&test_failing_with("flaky", "tests::fails", "x"), &context());

        assert_eq!(draft.title, "Flaky under load: tests::fails");
    }

    #[test]
    fn the_body_holds_what_a_reader_needs_to_reproduce_the_failure() {
        let failure = "assertion failed: odd <text>\n  left: \"a\"";
        let test = test_failing_with("khora-core::it", "tests::fails", failure);

        let body = draft_issue(&test, &context()).body;

        for part in [
            "khora-core::it",
            "tests::fails",
            "41",
            "53",
            failure,
            "abcdef0",
            "windows x86_64",
            "cargo t -E '(binary_id(=khora-core::it) & test(=tests::fails))'",
        ] {
            assert!(body.contains(part), "`{part}` is not in:\n{body}");
        }
    }

    #[test]
    fn a_private_path_is_replaced_in_any_case_and_with_either_slash() {
        // The first letter grows once in lower case: positions found in a
        // lowered copy of the text would be shifted in the text itself.
        let failure = "\u{130} at C:\\Users\\someone\\repo\\src\\one.rs\n\
                       at C:/Users/someone/repo/src/two.rs\n\
                       at c:\\users\\SOMEONE\\three.rs\n\
                       at C:\\Users/someone\\four.rs \u{e9}";

        let body = draft_issue(&test_failing_with("flaky", "a", failure), &context()).body;

        let folded = body.replace('\\', "/").to_lowercase();
        assert!(!folded.contains("someone"), "a private path is in:\n{body}");
        for kept in [
            "\u{130}", "<home>", "one.rs", "two.rs", "three.rs", "four.rs", "\u{e9}",
        ] {
            assert!(body.contains(kept), "`{kept}` is not in:\n{body}");
        }
    }

    #[test]
    fn a_private_path_printed_with_doubled_backslashes_is_replaced() {
        let failure = format!("no file {:?}", r"C:\Users\someone\repo\a.rs");

        let body = draft_issue(&test_failing_with("flaky", "a", &failure), &context()).body;

        assert!(!body.contains("someone"), "a private path is in:\n{body}");
        assert!(body.contains("a.rs"), "the file is not named in:\n{body}");
    }

    #[test]
    fn two_tests_never_share_a_file_even_where_case_is_ignored() {
        let tests = [
            ("flaky", "tests::a"),
            ("other", "tests::a"),
            ("flaky", "tests::A"),
            ("flaky", "tests_a"),
            ("flaky", "tests__a"),
            ("flaky", "tests--a"),
            ("flaky::tests", "a"),
        ];

        let names: BTreeSet<String> = tests
            .iter()
            .map(|(binary, name)| file_name(binary, name).to_lowercase())
            .collect();

        assert_eq!(names.len(), tests.len(), "{names:?}");
        assert_eq!(
            file_name("flaky", "tests::a"),
            file_name("flaky", "tests::a"),
            "one test keeps one file"
        );
    }

    #[test]
    fn a_file_name_is_valid_on_windows() {
        let long = "deep::".repeat(60);

        for name in ["a::b", "t::<u8>", "a/b\\c|d?e*f\"g\nh", "ends.", &long] {
            let file_name = file_name("khora-core::it", name);

            assert!(
                !file_name.contains(|ch: char| ch.is_control() || "<>:\"/\\|?*".contains(ch)),
                "{file_name:?}"
            );
            assert!(!file_name.is_empty() && file_name.len() <= 255);
            assert!(!file_name.ends_with(['.', ' ']), "{file_name:?}");
        }
    }
}
