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

//! What a trace summary holds of a schema, and the refusal it reads as.

use super::*;

mod shapes {
    use super::*;

    /// A colour written `#rrggbb`: it refuses every placeholder string.
    pub struct Hex;

    impl<'de> Deserialize<'de> for Hex {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let text = String::deserialize(deserializer)?;
            if text.len() == 7 && text.starts_with('#') {
                Ok(Self)
            } else {
                Err(serde::de::Error::custom("a colour is written #rrggbb"))
            }
        }
    }

    #[derive(Deserialize)]
    pub struct Tinted {
        pub tint: Hex,
    }

    /// A value only a self-describing input reads.
    #[derive(Deserialize)]
    #[serde(untagged)]
    pub enum Loose {
        Number(u32),
        Text(String),
    }

    #[derive(Deserialize)]
    pub struct Lax {
        pub loose: Loose,
    }
}

/// The summary of `schema` as its accessors read it.
fn read_off(schema: &Schema) -> TraceSummary {
    TraceSummary {
        fingerprint: schema.fingerprint(),
        complete: schema.is_complete(),
        unsupported: schema.unsupported_shape().map(str::to_owned),
        stopped_at: schema.stopped_at().map(str::to_owned),
    }
}

/// A summary holds the schema's fingerprint, whether it is complete, its
/// unsupported shape and where its trace stopped.
#[test]
fn a_summary_holds_what_its_schema_says() {
    let pinned = schema_of::<Pinned>();
    let tinted = schema_of::<shapes::Tinted>();
    let lax = schema_of::<shapes::Lax>();

    assert_eq!(TraceSummary::of(&pinned), read_off(&pinned));
    assert!(TraceSummary::of(&pinned).complete);
    let stopped = TraceSummary::of(&tinted);
    assert_eq!(stopped, read_off(&tinted));
    assert_eq!(
        stopped.stopped_at.as_deref(),
        Some("the field `tint` of `Tinted`")
    );
    let unsupported = TraceSummary::of(&lax);
    assert_eq!(unsupported, read_off(&lax));
    assert!(!unsupported.complete && unsupported.unsupported.is_some());
}

/// A summary refuses by its first problem: an unsupported shape first, else
/// an incomplete trace naming where it stopped when known; a complete one is
/// not refused.
#[test]
fn a_summary_refuses_by_its_first_problem() {
    let tinted = "the component `Tinted`";
    let field = "the field `tint` of `Tinted`";
    let summary =
        |complete: bool, unsupported: Option<&str>, stopped_at: Option<&str>| TraceSummary {
            fingerprint: 0,
            complete,
            unsupported: unsupported.map(str::to_owned),
            stopped_at: stopped_at.map(str::to_owned),
        };

    assert_eq!(summary(true, None, None).refusal(tinted), None);
    let stopped = summary(false, None, Some(field))
        .refusal(tinted)
        .expect("refused");
    assert!(
        stopped.starts_with(
            "the saved form of the component `Tinted` could not be traced in full, \
             stopping at the field `tint` of `Tinted`: "
        ) && !stopped.contains("  ")
            && !stopped.contains('\n'),
        "{stopped:?}"
    );
    let unknown = summary(false, None, None).refusal(tinted).expect("refused");
    assert!(
        unknown
            .starts_with("the saved form of the component `Tinted` could not be traced in full: "),
        "{unknown:?}"
    );
    assert_eq!(
        summary(false, Some("an untagged enum"), Some(field)).refusal(tinted),
        Some(shape_refusal::shape_refusal(tinted, "an untagged enum")),
        "a shape only a self-describing input reads is named first"
    );
}
