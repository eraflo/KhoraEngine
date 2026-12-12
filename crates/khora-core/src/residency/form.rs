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

//! [`Form`]: one aspect of an asset's copy on a device.

/// One aspect in which a residency makes an asset's copy: a texture read as sRGB or linear, a mesh with tangents.
///
/// Each form of a source is a copy of its own. The base form's copy is kept
/// under the source's uuid, any other under
/// [`AssetUUID::form_of`](crate::asset::AssetUUID::form_of) its label.
pub trait Form: Copy + Eq + std::hash::Hash + std::fmt::Debug + Send + Sync + 'static {
    /// The form a source is made in when nothing names another.
    const BASE: Self;
    /// Every form, the base among them.
    const ALL: &'static [Self];

    /// Returns the form's name, as a dependent names it: the base form's is empty.
    fn label(self) -> &'static str;
}

/// The one form of a residency that makes each source in a single aspect.
impl Form for () {
    const BASE: Self = ();
    const ALL: &'static [Self] = &[()];

    fn label(self) -> &'static str {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::Form;

    #[test]
    fn the_unit_form_is_the_base_and_its_label_is_empty() {
        assert_eq!(<() as Form>::ALL, &[()]);
        assert_eq!(<() as Form>::BASE.label(), "");
    }
}
