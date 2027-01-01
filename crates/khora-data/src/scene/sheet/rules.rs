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

//! [`Rules`], how the fields of one component merge.

use khora_core::merge::MergeRule;

use super::leaf_path::{LeafPath, LeafStep};
use crate::scene::component_registration::{registration_named, FieldMerge};
use crate::scene::declared::DeclaredRecord;

/// What a component says of how its fields merge: a Rust one's derive, or a script's declaration.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::scene) struct Rules<'d> {
    derived: &'d [FieldMerge],
    declared: Option<&'d DeclaredRecord>,
}

impl<'d> Rules<'d> {
    /// Returns the rules of the component `name`, one of `declared` when a script declares it.
    pub(in crate::scene) fn of(name: &str, declared: &'d [DeclaredRecord]) -> Self {
        match registration_named(name) {
            Some(registration) => Self::derived(registration.merge),
            None => Self {
                derived: &[],
                declared: declared.iter().find(|one| one.name == name),
            },
        }
    }

    /// Returns the rules a component's derive gives.
    pub(super) fn derived(derived: &'d [FieldMerge]) -> Self {
        Self {
            derived,
            declared: None,
        }
    }

    /// Returns the rule given at `path`, and the ends of its number's type.
    pub(super) fn rule(self, path: &LeafPath) -> Option<(MergeRule, Option<(i128, i128)>)> {
        if let Some(field) = self.field(path) {
            return Some((field.rule, field.range));
        }
        let field = self.declared?.field(own_field(path)?)?;
        // A script's `int` holds to its ends as its record does.
        field.merge.map(|rule| (rule, None))
    }

    /// Returns whether the value at `path` is compared and replaced whole.
    pub(super) fn is_whole(self, path: &LeafPath) -> bool {
        self.field(path).is_some_and(|field| field.whole)
    }

    /// Returns the greatest difference taken for none at `path`, `0` when there is none.
    pub(super) fn tolerance(self, path: &LeafPath) -> f64 {
        self.field(path).map_or(0.0, |field| field.tolerance)
    }

    fn field(self, path: &LeafPath) -> Option<&'d FieldMerge> {
        let name = own_field(path)?;
        self.derived.iter().find(|rule| rule.field == name)
    }
}

/// Returns the field `path` names, when it is one of the component's own.
fn own_field(path: &LeafPath) -> Option<&str> {
    match path.0.as_slice() {
        [LeafStep::Field(field)] => Some(field),
        _ => None,
    }
}
