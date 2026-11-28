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

//! What a serde visitor says it expects, and the shapes known by it: the
//! schema trace and the positional reader read those shapes alike.

use std::fmt;

use serde::de::Visitor;

/// What serde's visitor of an adjacently tagged enum expects, before the enum's name.
pub(super) const ADJACENTLY_TAGGED: &str = "adjacently tagged enum ";

/// What serde's visitor of an internally tagged enum expects, before the enum's name.
pub(super) const INTERNALLY_TAGGED: &str = "internally tagged enum ";

/// What serde's visitor of a struct variant expects, before its enum and variant.
pub(super) const STRUCT_VARIANT: &str = "struct variant ";

/// What serde's visitor of a struct expects, before the struct's name.
pub(super) const STRUCT: &str = "struct ";

/// What serde's visitor of the content of an adjacently tagged enum's unit
/// variant expects, before its enum and variant.
const UNIT_VARIANT: &str = "unit variant ";

/// Returns what `visitor` says it expects, as an error message would.
pub(super) fn expected<'de, V: Visitor<'de>>(visitor: &V) -> String {
    /// Shows a visitor's expectation.
    struct Expecting<'v, V>(&'v V);

    impl<'de, V: Visitor<'de>> fmt::Display for Expecting<'_, V> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.0.expecting(f)
        }
    }

    Expecting(visitor).to_string()
}

/// Returns whether `visitor` reads the content of an adjacently tagged enum's
/// unit variant: none is written, so nothing is read.
///
/// Serde reads that content by its shape (`deserialize_any`), and takes a unit.
pub(crate) fn reads_unit_variant<'de, V: Visitor<'de>>(visitor: &V) -> bool {
    expected(visitor).starts_with(UNIT_VARIANT)
}

#[cfg(test)]
mod tests {
    use serde::de::{self, IgnoredAny};

    use super::*;

    /// A visitor expecting what serde's visitor of a unit variant's content does.
    struct UnitContent;

    impl<'de> Visitor<'de> for UnitContent {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("unit variant Signal::Off")
        }

        fn visit_unit<E: de::Error>(self) -> Result<(), E> {
            Ok(())
        }
    }

    /// A unit variant's content is known by its expectation; another value is not.
    #[test]
    fn reads_unit_variant_knows_only_a_unit_variants_content() {
        assert!(reads_unit_variant(&UnitContent));
        assert!(!reads_unit_variant(&IgnoredAny));
    }

    /// The expectation reads as the visitor writes it.
    #[test]
    fn expected_reads_the_visitors_expectation() {
        assert_eq!(expected(&UnitContent), "unit variant Signal::Off");
    }
}
