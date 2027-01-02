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

//! [`EntityProblem`]: what a check over entities found wrong with one of them.

use khora_core::ecs::entity::EntityId;
use khora_core::problems::ProblemSeverity;

/// What is wrong with one entity: a component it lacks, or components that do not go together.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityProblem {
    /// The entity the problem is on.
    pub entity: EntityId,
    /// The registered name of the component the problem is shown under.
    pub component: &'static str,
    /// How much it matters.
    pub severity: ProblemSeverity,
    /// What is wrong, in words: the same words while the problem lasts, as they tell it from another.
    pub message: String,
}
