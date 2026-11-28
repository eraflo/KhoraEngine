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

//! The boot's refusal of a saved value whose saved form cannot be traced in full.

/// Returns the boot's refusal of `saved`, a saved value named for a person,
/// from what its trace says: one sentence, `None` for a complete trace.
///
/// `unsupported` is the first shape only a self-describing input reads;
/// `stopped_at`, the field where the trace stopped, when it knows it.
pub(crate) fn trace_refusal(
    saved: &str,
    unsupported: Option<&str>,
    complete: bool,
    stopped_at: Option<&str>,
) -> Option<String> {
    if let Some(shape) = unsupported {
        return Some(shape_refusal(saved, shape));
    }
    if complete {
        return None;
    }
    let at = stopped_at.map_or_else(String::new, |field| format!(", stopping at {field}"));
    Some(format!(
        "the saved form of {saved} could not be traced in full{at}: no snapshot can \
         keep a value whose form is not known in full, so each type it holds must read \
         any value of the shape it declares"
    ))
}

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

    /// A complete trace is not refused; an incomplete one is, naming the
    /// value and, when known, the field where its trace stopped.
    #[test]
    fn trace_refusal_refuses_an_incomplete_trace_naming_where_it_stopped() {
        let tinted = "the component `Tinted`";
        let field = "the field `tint` of `Tinted`";

        assert_eq!(trace_refusal(tinted, None, true, None), None);
        let stopped = trace_refusal(tinted, None, false, Some(field)).expect("refused");
        assert!(
            stopped.starts_with(
                "the saved form of the component `Tinted` could not be traced in full, \
                 stopping at the field `tint` of `Tinted`: "
            ) && !stopped.contains("  ")
                && !stopped.contains('\n'),
            "{stopped:?}"
        );
        let unknown = trace_refusal(tinted, None, false, None).expect("refused");
        assert!(
            unknown.starts_with(
                "the saved form of the component `Tinted` could not be traced in full: "
            ),
            "{unknown:?}"
        );
        assert_eq!(
            trace_refusal(tinted, Some("an untagged enum"), false, Some(field)),
            Some(shape_refusal(tinted, "an untagged enum")),
            "a shape only a self-describing input reads is named first"
        );
    }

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
