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

//! [`LeafPath`], where a value sits inside a component.

/// The steps from a component down to one of its values; empty for the whole component.
///
/// Displays as a report names a place: `translation`, `light_type.Point.range`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct LeafPath(pub Vec<LeafStep>);

impl std::fmt::Display for LeafPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, LeafStep::Field(name) | LeafStep::Variant(name)) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            f.write_str(name)?;
        }
        Ok(())
    }
}

/// One step of a [`LeafPath`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LeafStep {
    /// Into a struct's field, by name.
    Field(String),
    /// Into what an enum's variant carries, by the variant's name.
    Variant(String),
}
