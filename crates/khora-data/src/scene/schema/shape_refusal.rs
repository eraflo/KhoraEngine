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

//! The boot's refusal of a saved value holding a shape only a
//! self-describing input reads: see [`TraceSummary::refusal`](super::TraceSummary::refusal).

/// Returns the refusal of `saved`, a saved value named for a person, for
/// holding `shape`, one sentence.
pub(crate) fn shape_refusal(saved: &str, shape: &str) -> String {
    format!(
        "{saved} saves {shape}, which only a self-describing input reads: a saved \
         value is read back by the shape its type declares, so use an externally or \
         adjacently tagged enum, and fields of its own"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal names the value and the shape, in one sentence.
    #[test]
    fn shape_refusal_names_the_value_and_the_shape_in_one_sentence() {
        let refusal = shape_refusal("the material `Glass`", "an untagged enum");
        assert!(
            refusal.starts_with("the material `Glass` saves an untagged enum, ")
                && !refusal.contains("  ")
                && !refusal.contains('\n'),
            "{refusal:?}"
        );
    }
}
