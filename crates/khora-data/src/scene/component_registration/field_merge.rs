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

//! [`FieldMerge`], how a component's field merges.

use khora_core::merge::MergeRule;

/// How one field of a component is compared and merged, as its derive declares it.
///
/// # Examples
///
/// ```
/// use khora_data::{assets, ecs, scene};
/// use khora_macros::Component;
///
/// #[derive(Debug, Clone, Default, Component)]
/// #[component(domain = Spatial)]
/// pub struct Purse {
///     #[component(merge = "relative")]
///     pub coins: u32,
///     #[component(tolerance = 0.01)]
///     pub weight: f32,
/// }
///
/// fn main() {
///     let merge = scene::registration_of("Purse").expect("registered").merge;
///     assert_eq!(merge.len(), 2);
/// }
/// ```
///
/// A rule that computes is refused on a value that is no number, and a
/// tolerance on one no difference is measured on:
///
/// ```compile_fail
/// use khora_data::{assets, ecs, scene};
/// use khora_macros::Component;
///
/// #[derive(Debug, Clone, Default, Component)]
/// #[component(domain = Spatial)]
/// pub struct Purse {
///     #[component(merge = "relative")]
///     pub owner: String,
/// }
///
/// fn main() {}
/// ```
///
/// ```compile_fail
/// use khora_data::{assets, ecs, scene};
/// use khora_macros::Component;
///
/// #[derive(Debug, Clone, Default, Component)]
/// #[component(domain = Spatial)]
/// pub struct Purse {
///     #[component(tolerance = 0.01)]
///     pub coins: u32,
/// }
///
/// fn main() {}
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldMerge {
    /// The field, by its current name.
    pub field: &'static str,
    /// What a merge keeps when both sides moved it.
    pub rule: MergeRule,
    /// The greatest difference taken for none; `0` when the field declares none.
    pub tolerance: f64,
    /// Whether the field is compared and replaced whole, whatever it holds.
    pub whole: bool,
    /// The ends of an integer field whose rule computes, else `None`.
    pub range: Option<(i128, i128)>,
}
