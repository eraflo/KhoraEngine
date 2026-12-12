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

//! [`Needed`]: a dependency's device copy a residency's copy is made on, in the form it needs.

use crate::asset::{AssetKind, AssetUUID};

/// A dependency a copy is made on, named by its asset and the label of the form it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Needed {
    /// The kind of the dependency's source.
    pub kind: AssetKind,
    /// The dependency's source.
    pub uuid: AssetUUID,
    /// The label of the form needed ([`Form::label`](super::Form::label)); empty for the base form.
    pub form: &'static str,
}

impl Needed {
    /// Returns the dependency `uuid` of `kind`, needed in its base form.
    pub fn base(kind: AssetKind, uuid: AssetUUID) -> Self {
        Self {
            kind,
            uuid,
            form: "",
        }
    }

    /// Returns the dependency `uuid` of `kind`, needed in the form labelled `form`.
    pub fn in_form(kind: AssetKind, uuid: AssetUUID, form: &'static str) -> Self {
        Self { kind, uuid, form }
    }
}

#[cfg(test)]
mod tests {
    use super::Needed;
    use crate::asset::{AssetKind, AssetUUID};

    const SHEET: AssetKind = AssetKind::__declare("residency_needed_sheet");

    #[test]
    fn a_dependency_needed_in_its_base_form_names_the_empty_label() {
        let uuid = AssetUUID::new_v5("sheet");
        assert_eq!(
            Needed::base(SHEET, uuid),
            Needed {
                kind: SHEET,
                uuid,
                form: "",
            }
        );
    }

    #[test]
    fn a_dependency_needed_in_a_form_names_its_label() {
        let uuid = AssetUUID::new_v5("sheet");
        assert_eq!(
            Needed::in_form(SHEET, uuid, "srgb"),
            Needed {
                kind: SHEET,
                uuid,
                form: "srgb",
            }
        );
    }

    #[test]
    fn the_base_form_named_by_its_label_is_the_base_form() {
        let uuid = AssetUUID::new_v5("sheet");
        assert_eq!(Needed::in_form(SHEET, uuid, ""), Needed::base(SHEET, uuid));
    }
}
