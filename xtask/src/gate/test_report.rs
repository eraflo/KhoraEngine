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

//! Reads nextest's `JUnit` report, and names tests back to nextest.

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

/// A test's identity in the workspace.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TestId {
    /// The nextest id of the binary holding the test.
    pub binary: String,
    /// The test's full path in its binary.
    pub name: String,
}

/// One run of one test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestResult {
    /// The test that ran.
    pub id: TestId,
    /// The failure's text, or `None` when the test passed.
    pub failure: Option<String>,
}

/// Reads each test run of a nextest `JUnit` document, in the document's order.
///
/// A test run several times gives as many results, all of one id.
///
/// # Errors
///
/// Fails when the document is truncated or is not a nextest report.
pub fn read_test_report(junit: &str) -> Result<Vec<TestResult>> {
    let mut results: Vec<TestResult> = Vec::new();
    let mut open: Vec<&str> = Vec::new();
    let mut binary = String::new();
    let mut root_closed = false;
    let mut rest = junit;
    while let Some(at) = rest.find('<') {
        let (text, markup) = (&rest[..at], &rest[at + 1..]);
        if let Some(declaration) = markup.strip_prefix('?') {
            rest = declaration.split_once("?>").context("cut short")?.1;
            continue;
        }
        let (tag, after) = Tag::read(markup)?;
        rest = after;
        // The text of a failure ends at the tag that closes it.
        if let (["testsuites", "testsuite", "testcase", "failure" | "error"], Some(result)) =
            (&open[..], results.last_mut())
        {
            result
                .failure
                .get_or_insert_default()
                .push_str(&decode(text)?);
        }
        if tag.closes {
            ensure!(open.pop() == Some(tag.name), "`{}` is not open", tag.name);
            root_closed = open.is_empty();
            continue;
        }
        ensure!(!root_closed, "text after the report");
        let named = || tag.attribute("name")?.context("an element has no name");
        ensure!(
            !open.is_empty() || tag.name == "testsuites",
            "the root is `{}`",
            tag.name
        );
        match (&open[..], tag.name) {
            (["testsuites"], "testsuite") => binary = without_stress_run(&named()?).to_owned(),
            (["testsuites", "testsuite"], "testcase") => results.push(TestResult {
                id: TestId {
                    binary: binary.clone(),
                    name: named()?,
                },
                failure: None,
            }),
            (["testsuites", "testsuite", "testcase"], "failure" | "error") => {
                // A test that ends without a panic leaves no text, only a type.
                let kind = tag.attribute("type")?.filter(|_| tag.is_empty);
                if let Some(result) = results.last_mut() {
                    let failure = result.failure.get_or_insert_default();
                    failure.push_str(&kind.unwrap_or_default());
                }
            }
            _ => {}
        }
        if tag.is_empty {
            root_closed = open.is_empty();
        } else {
            open.push(tag.name);
        }
    }
    ensure!(root_closed, "the report is cut short, or is none");
    Ok(results)
}

/// Returns the nextest filter selecting exactly `tests`.
pub fn rerun_filter(tests: &[TestId]) -> String {
    let filters: Vec<String> = tests
        .iter()
        .map(|test| {
            let (binary, name) = (escaped(&test.binary), escaped(&test.name));
            format!("(binary_id(={binary}) & test(={name}))")
        })
        .collect();
    filters.join(" + ")
}

/// Escapes in `name` what ends a value in nextest's filters.
fn escaped(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    for ch in name.chars() {
        if matches!(ch, '\\' | ',' | ')') {
            text.push('\\');
        }
        text.push(ch);
    }
    text
}

/// One tag of the report, its attributes still encoded.
struct Tag<'a> {
    name: &'a str,
    attributes: &'a str,
    closes: bool,
    is_empty: bool,
}

impl<'a> Tag<'a> {
    /// Reads the tag that starts `markup`, after its `<`, and returns what follows it.
    fn read(markup: &'a str) -> Result<(Self, &'a str)> {
        let mut quoted = false;
        let end = markup
            .find(|ch| {
                quoted ^= ch == '"';
                ch == '>' && !quoted
            })
            .context("a tag is cut short")?;
        let (inside, after) = (&markup[..end], &markup[end + 1..]);
        let (inside, closes) = match inside.strip_prefix('/') {
            Some(name) => (name, true),
            None => (inside, false),
        };
        let (inside, is_empty) = match inside.strip_suffix('/') {
            Some(start) => (start, true),
            None => (inside, false),
        };
        let (name, attributes) = inside
            .split_once(char::is_whitespace)
            .unwrap_or((inside, ""));
        let tag = Self {
            name,
            attributes,
            closes,
            is_empty,
        };
        Ok((tag, after))
    }

    /// Returns the decoded value of the attribute `name`, `None` when the tag has none.
    fn attribute(&self, name: &str) -> Result<Option<String>> {
        let mut rest = self.attributes;
        while let Some((key, after)) = rest.split_once("=\"") {
            let (value, after) = after.split_once('"').context("an attribute is cut short")?;
            if key.trim() == name {
                return decode(value).map(Some);
            }
            rest = after;
        }
        Ok(None)
    }
}

/// Returns a suite's name without the `@stress-N` a repeated run adds to it.
fn without_stress_run(suite: &str) -> &str {
    match suite.rsplit_once("@stress-") {
        Some((binary, run)) if run.parse::<u32>().is_ok() => binary,
        _ => suite,
    }
}

/// Replaces the entities of `text` by the characters they stand for.
fn decode(text: &str) -> Result<String> {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        let (entity, after) = after.split_once(';').context("an entity is cut short")?;
        decoded.push_str(before);
        decoded.push(match entity {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => numeric_entity(entity).with_context(|| format!("unknown entity `{entity}`"))?,
        });
        rest = after;
    }
    decoded.push_str(rest);
    Ok(decoded)
}

/// Returns the character of `#65` or `#x41`.
fn numeric_entity(entity: &str) -> Option<char> {
    let number = entity.strip_prefix('#')?;
    let code = match number.strip_prefix(['x', 'X']) {
        Some(hexadecimal) => u32::from_str_radix(hexadecimal, 16),
        None => number.parse(),
    };
    char::from_u32(code.ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="2" failures="1" errors="0" uuid="7f0c" timestamp="2026-12-30T10:00:00.000+01:00" time="0.186">
    <testsuite name="flaky" tests="2" disabled="0" errors="0" failures="1">
        <testcase name="tests::passes" classname="flaky" timestamp="2026-12-30T10:00:00.000+01:00" time="0.021">
        </testcase>
        <testcase name="tests::fails" classname="flaky" timestamp="2026-12-30T10:00:00.000+01:00" time="0.027">
            <failure message="thread &apos;tests::fails&apos; (59792) panicked at src\lib.rs:4:26" type="test failure with exit code 101">thread &apos;tests::fails&apos; (59792) panicked at src\lib.rs:4:26:
assertion `left == right` failed: odd &lt;text&gt;
  left: &quot;a&lt;b&gt;&amp;\&quot;c\&quot; ]]&gt;&quot;
 right: &quot;d&quot;</failure>
            <system-out>
running 1 test
</system-out>
            <system-err></system-err>
        </testcase>
    </testsuite>
</testsuites>"#;

    const SAMPLE_FAILURE: &str = r#"thread 'tests::fails' (59792) panicked at src\lib.rs:4:26:
assertion `left == right` failed: odd <text>
  left: "a<b>&\"c\" ]]>"
 right: "d""#;

    fn id(binary: &str, name: &str) -> TestId {
        TestId {
            binary: binary.to_owned(),
            name: name.to_owned(),
        }
    }

    fn passed(binary: &str, name: &str) -> TestResult {
        TestResult {
            id: id(binary, name),
            failure: None,
        }
    }

    /// Wraps `suites` in the root element nextest writes.
    fn document(suites: &str) -> String {
        format!("<testsuites name=\"nextest-run\" tests=\"1\">{suites}</testsuites>")
    }

    fn read(junit: &str) -> Vec<TestResult> {
        read_test_report(junit).expect("a nextest report")
    }

    #[test]
    fn a_report_gives_each_test_with_its_failure_decoded() {
        let failed = TestResult {
            id: id("flaky", "tests::fails"),
            failure: Some(SAMPLE_FAILURE.to_owned()),
        };

        assert_eq!(
            read(SAMPLE),
            [passed("flaky", "tests::passes"), failed],
            "the sample nextest wrote"
        );
    }

    #[test]
    fn a_stressed_test_gives_one_result_per_run_under_one_id() {
        let suites: String = (0..3)
            .map(|run| {
                let failure = if run == 1 {
                    "<failure type=\"t\">second run</failure>"
                } else {
                    ""
                };
                format!(
                    "<testsuite name=\"khora-core::it@stress-{run}\">\
                     <testcase name=\"a::b\" classname=\"khora-core::it@stress-{run}\">{failure}\
                     </testcase></testsuite>"
                )
            })
            .collect();

        let results = read(&document(&suites));

        assert!(results
            .iter()
            .all(|result| result.id == id("khora-core::it", "a::b")));
        let failures: Vec<Option<&str>> = results
            .iter()
            .map(|result| result.failure.as_deref())
            .collect();
        assert_eq!(failures, [None, Some("second run"), None]);
    }

    #[test]
    fn an_error_element_is_a_failure() {
        let results = read(&document(
            "<testsuite name=\"flaky\"><testcase name=\"a\">\
             <error type=\"t\">could not start</error></testcase></testsuite>",
        ));

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].failure.as_deref(), Some("could not start"));
    }

    #[test]
    fn an_element_closed_at_once_is_read_like_an_empty_one() {
        let results = read(&document(
            "<testsuite name=\"flaky\"><testcase name=\"a\"/>\
             <testcase name=\"b\"><failure type=\"exit code 3\"/></testcase>\
             <testcase name=\"c\"/></testsuite>",
        ));

        let failed: Vec<(&str, bool)> = results
            .iter()
            .map(|result| (result.id.name.as_str(), result.failure.is_some()))
            .collect();
        assert_eq!(failed, [("a", false), ("b", true), ("c", false)]);
    }

    #[test]
    fn a_failure_without_text_gives_its_type() {
        let results = read(&document(
            "<testsuite name=\"flaky\"><testcase name=\"a\">\
             <failure type=\"test failure with exit code 3\"/></testcase></testsuite>",
        ));

        assert_eq!(
            results[0].failure.as_deref(),
            Some("test failure with exit code 3")
        );
    }

    #[test]
    fn an_output_that_quotes_a_report_adds_no_result() {
        let results = read(&document(
            "<testsuite name=\"flaky\"><testcase name=\"a\"><system-out>\
             &lt;/testcase&gt;&lt;testcase name=&quot;z&quot;&gt;&lt;failure&gt;no&lt;/failure&gt;\
             </system-out></testcase></testsuite>",
        ));

        assert_eq!(results, [passed("flaky", "a")]);
    }

    #[test]
    fn entities_are_decoded_in_names_and_numeric_ones_too() {
        let results = read(&document(
            "<testsuite name=\"a&amp;b\"><testcase name=\"t::&lt;u8&gt;\">\
             <failure>&#65;&#x42;&amp;lt;</failure></testcase></testsuite>",
        ));

        assert_eq!(
            results,
            [TestResult {
                id: id("a&b", "t::<u8>"),
                failure: Some("AB&lt;".to_owned()),
            }]
        );
    }

    #[test]
    fn a_report_of_no_test_holds_no_result() {
        assert_eq!(read(&document("")), []);
        assert_eq!(read("<testsuites name=\"nextest-run\" tests=\"0\"/>"), []);
    }

    #[test]
    fn a_report_cut_anywhere_is_an_error() {
        for end in 0..SAMPLE.len() {
            assert!(
                read_test_report(&SAMPLE[..end]).is_err(),
                "cut after {end} bytes, the report was read"
            );
        }
    }

    #[test]
    fn a_document_that_is_no_report_is_an_error() {
        for foreign in [
            "error: could not compile `khora-core`",
            "{\"tests\": []}",
            "<html><body>testsuites</body></html>",
        ] {
            assert!(read_test_report(foreign).is_err(), "read: {foreign}");
        }
    }

    #[test]
    fn a_filter_selects_one_test_by_its_binary_and_name() {
        assert_eq!(
            rerun_filter(&[id("khora-core::it", "a::b")]),
            "(binary_id(=khora-core::it) & test(=a::b))"
        );
    }

    #[test]
    fn a_filter_joins_the_tests_it_selects() {
        assert_eq!(
            rerun_filter(&[id("flaky", "a"), id("other", "b")]),
            "(binary_id(=flaky) & test(=a)) + (binary_id(=other) & test(=b))"
        );
    }

    #[test]
    fn a_filter_escapes_what_nextest_reads_as_its_own_syntax() {
        // The benches' names hold them. Nextest refuses an escaped `(`.
        for (name, escaped) in [
            (
                "ECS Queries/Transversal Join (Spatial & Render)",
                r"ECS Queries/Transversal Join (Spatial & Render\)",
            ),
            (
                "Scene load, 10k entities/snapshot",
                r"Scene load\, 10k entities/snapshot",
            ),
            (r"a\b", r"a\\b"),
        ] {
            assert_eq!(
                rerun_filter(&[id("khora-data::bench/data", name)]),
                format!("(binary_id(=khora-data::bench/data) & test(={escaped}))")
            );
        }
    }
}
