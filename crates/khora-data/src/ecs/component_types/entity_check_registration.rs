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

//! [`EntityCheckRegistration`]: a check over entities, for what no single component value shows.

use crate::ecs::{EntityProblem, World};

/// A check over the entities of a world: what one lacks, or holds together.
///
/// Submitted with `inventory::submit!`. It reads the world and rewrites no
/// value. What the engine cannot use in one component's own value is that
/// component's `#[component(check = …)]`.
pub struct EntityCheckRegistration {
    /// The check's name, its own among the entity checks.
    pub name: &'static str,
    /// Returns every problem found in a world, one entry per entity and problem.
    pub check: fn(&World) -> Vec<EntityProblem>,
}

inventory::collect!(EntityCheckRegistration);

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::EntityCheckRegistration;

    /// Two entity checks never share a name, and the engine's own check of the
    /// meshes with no material is among them.
    #[test]
    fn each_entity_check_is_registered_under_a_name_of_its_own() {
        let names: Vec<&str> = inventory::iter::<EntityCheckRegistration>
            .into_iter()
            .map(|registration| registration.name)
            .collect();

        assert!(
            names.contains(&"mesh_without_material"),
            "registered: {names:?}"
        );
        let unique: BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(unique.len(), names.len(), "a name twice: {names:?}");
    }
}
