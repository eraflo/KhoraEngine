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

//! The reference of known lines, `xtask/smoke.toml`.

use serde::Deserialize;

use super::known_line::KnownLine;

/// The lines each application is known to log.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    /// The sandbox's, `[[sandbox]]`.
    #[serde(default)]
    pub sandbox: Vec<KnownLine>,
    /// The editor's, `[[editor]]`.
    #[serde(default)]
    pub editor: Vec<KnownLine>,
}

impl Reference {
    /// Reads a reference from the text of its TOML file.
    ///
    /// # Errors
    ///
    /// When `text` is not TOML, names a table or a field that does not exist,
    /// or holds an entry without its `line` or its `why`.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        Ok(toml::from_str(text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_reads_the_lines_of_each_application() {
        let reference = Reference::parse(
            r#"
            [[sandbox]]
            line = "WARN khora_control::analysis: *"
            why = "a debug build is slow"
            at_most = 3

            [[editor]]
            line = 'ERROR wgpu_hal::vulkan::instance: *C:\Program Files*'
            why = "an overlay left behind"
            sometimes = true

            [[sandbox]]
            line = "WARN app: b"
            why = "known"
            "#,
        )
        .expect("the reference reads");

        let known = |line: &str, why: &str, at_most, sometimes| KnownLine {
            line: line.to_owned(),
            why: why.to_owned(),
            at_most,
            sometimes,
        };
        assert_eq!(
            reference.sandbox,
            [
                known(
                    "WARN khora_control::analysis: *",
                    "a debug build is slow",
                    Some(3),
                    false
                ),
                known("WARN app: b", "known", None, false),
            ]
        );
        assert_eq!(
            reference.editor,
            [known(
                r"ERROR wgpu_hal::vulkan::instance: *C:\Program Files*",
                "an overlay left behind",
                None,
                true
            )]
        );
    }

    #[test]
    fn a_reference_without_a_table_knows_no_line_of_it() {
        assert_eq!(
            Reference::parse("").expect("an empty reference reads"),
            Reference::default()
        );
    }

    #[test]
    fn a_reference_with_a_mistake_is_refused() {
        for (mistake, text) in [
            ("not TOML", "[[sandbox"),
            ("an unknown table", "[[hub]]\nline = 'a'\nwhy = 'b'"),
            (
                "an unknown field",
                "[[editor]]\nline = 'a'\nwhy = 'b'\nat_least = 1",
            ),
            ("no line", "[[editor]]\nwhy = 'b'"),
            ("no why", "[[editor]]\nline = 'a'"),
        ] {
            assert!(Reference::parse(text).is_err(), "{mistake} is refused");
        }
    }
}
