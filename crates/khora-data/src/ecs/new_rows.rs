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

//! Where a new entity's components are written: one new row in each of its domains.

use crate::ecs::{AnyVec, ComponentKey, ComponentPage, ComponentRegistry, SemanticDomain};

/// The pages one new entity's components are pushed into, a page per domain.
///
/// See the book: concepts/ecs.md, "Pages".
pub struct NewRows<'a> {
    pages: &'a mut [ComponentPage],
    /// The page taking the entity's row in each domain, by [`SemanticDomain::index`].
    taken: [Option<u32>; SemanticDomain::COUNT],
    registry: &'a ComponentRegistry,
}

impl<'a> NewRows<'a> {
    /// Returns the rows to fill in the pages `taken`, slots of `pages`, one per domain.
    pub(crate) fn new(
        pages: &'a mut [ComponentPage],
        taken: [Option<u32>; SemanticDomain::COUNT],
        registry: &'a ComponentRegistry,
    ) -> Self {
        Self {
            pages,
            taken,
            registry,
        }
    }

    /// Returns the column to push the entity's component `key` into, exactly once.
    ///
    /// `None` when the entity is not being given that component.
    pub fn column_mut(&mut self, key: ComponentKey) -> Option<&mut dyn AnyVec> {
        let domain = self.registry.domain_of(key)?;
        let page = &mut self.pages[self.taken[domain.index()]? as usize];
        Some(page.columns.get_mut(&key)?.as_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::{Camera, Light, Transform, World};

    #[test]
    fn a_column_is_lent_for_the_components_given_and_no_other() {
        let mut world = World::new();
        let entity = world.spawn(());
        let (place, light) = (ComponentKey::of::<Transform>(), ComponentKey::of::<Light>());
        let domain = |key| world.components().domain_of(key);
        assert_ne!(domain(place), domain(light), "a row in each of two pages");
        let mut signature = vec![place, light];
        signature.sort();

        let placed = world.place_row(entity, signature, |rows| {
            assert!(
                rows.column_mut(ComponentKey::of::<Camera>()).is_none(),
                "not given"
            );
            assert!(
                rows.column_mut(ComponentKey::named("Never")).is_none(),
                "unknown"
            );
            let column = rows.column_mut(light).expect("given, in its domain's page");
            column
                .as_any_mut()
                .downcast_mut::<Vec<Light>>()
                .expect("lights")
                .push(Light::default());
            let column = rows.column_mut(place).expect("given, in another page");
            column
                .as_any_mut()
                .downcast_mut::<Vec<Transform>>()
                .expect("places")
                .push(Transform::default());
        });

        assert!(placed);
        assert!(world.get::<Light>(entity).is_some());
        assert!(world.get::<Transform>(entity).is_some());
    }
}
