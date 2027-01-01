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

//! [`MergeRule`], what a merge keeps of a value both sides moved.

use serde::{Deserialize, Serialize};

/// What a merge keeps of a value the game and the level both moved.
///
/// A value only one side moved is that side's, whatever the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum MergeRule {
    /// The game's value.
    #[default]
    Keep,
    /// The level's value, plus what the game added to the one it started from.
    Relative,
    /// The greater of the two values.
    Highest,
    /// Each element of a list by itself: what either added or changed is kept.
    List,
}

#[cfg(test)]
mod tests {
    use super::MergeRule;

    /// A field that declares nothing keeps the game's value.
    #[test]
    fn keep_is_the_rule_of_a_field_that_names_none() {
        assert_eq!(MergeRule::default(), MergeRule::Keep);
    }
}
