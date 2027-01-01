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

//! What is shown of a tool's output, the whole staying in its log.

/// Returns the first `most` lines of `output`, then how many were left out.
///
/// Blank lines at both ends go.
pub fn shorten(output: &str, most: usize) -> String {
    let lines: Vec<&str> = output.trim().lines().collect();
    let shown = lines[..lines.len().min(most)].join("\n");
    match lines.len().saturating_sub(most) {
        0 => shown,
        left => format!("{shown}\n… {left} more lines"),
    }
}

/// Returns what nextest says of its run as a whole, such as `12 tests run: 12 passed, 0 skipped`.
pub fn test_summary(output: &str) -> Option<&str> {
    let line = output
        .lines()
        .rfind(|line| line.trim_start().starts_with("Summary ["))?;
    Some(line.split_once(']')?.1.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_output_is_shown_whole_without_its_blank_ends() {
        assert_eq!(shorten("\n a\nb\n\n", 3), "a\nb");
        assert_eq!(shorten("a\nb\nc", 3), "a\nb\nc");
        assert_eq!(shorten("", 3), "");
    }

    #[test]
    fn a_long_output_is_cut_and_says_how_much_is_left() {
        assert_eq!(shorten("a\nb\nc\nd", 2), "a\nb\n… 2 more lines");
    }

    #[test]
    fn the_summary_is_read_from_the_last_line_that_holds_one() {
        let output = "    PASS [ 0.1s] a\n     Summary [  21.3s] 12 tests run: 11 passed, 1 failed, 0 skipped\n        FAIL b";

        assert_eq!(
            test_summary(output),
            Some("12 tests run: 11 passed, 1 failed, 0 skipped")
        );
    }

    #[test]
    fn an_output_without_a_run_has_no_summary() {
        assert_eq!(test_summary("error: could not compile"), None);
    }
}
