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

use khora_core::ecs::entity::EntityId;

use crate::ecs::component_types::component_key::KeySet;
use crate::ecs::{
    AnyVec, ComponentKey, ComponentPage, ComponentRegistry, PageIndex, SemanticDomain, Tick,
};

/// The pages one new entity's components are pushed into, a page per domain.
///
/// Dropped before the entity was added, it takes back the values pushed.
///
/// See the book: concepts/ecs.md, "Pages".
pub struct NewRows<'a> {
    pages: &'a mut [ComponentPage],
    /// The page taking the entity's row in each domain, by [`SemanticDomain::index`].
    taken: [Option<u32>; SemanticDomain::COUNT],
    /// The markers the entity is given, by domain: a page may still know one that left its own.
    markers: &'a [Vec<ComponentKey>; SemanticDomain::COUNT],
    registry: &'a ComponentRegistry,
}

impl<'a> NewRows<'a> {
    /// Returns the rows to fill in the pages `taken`, slots of `pages`, one per domain.
    ///
    /// Each page already knows those of `markers` in its domain.
    pub(crate) fn new(
        pages: &'a mut [ComponentPage],
        taken: [Option<u32>; SemanticDomain::COUNT],
        markers: &'a [Vec<ComponentKey>; SemanticDomain::COUNT],
        registry: &'a ComponentRegistry,
    ) -> Self {
        Self {
            pages,
            taken,
            markers,
            registry,
        }
    }

    /// Returns the column to push the entity's component `key` into, exactly once.
    ///
    /// `None` when the entity is not being given that component.
    pub fn column_mut(&mut self, key: ComponentKey) -> Option<&mut dyn AnyVec> {
        let domain = self.registry.domain_of(key)?;
        let page = &mut self.pages[self.taken[domain.index()]? as usize];
        let given = page.columns.contains_key(&key) || self.markers[domain.index()].contains(&key);
        page.values_mut(key).filter(|_| given)
    }

    /// Adds `entity` to each page taken, its values written at `now`; returns its row in each.
    ///
    /// # Panics
    ///
    /// If a component did not write exactly one value: nothing is added then.
    pub(crate) fn complete(
        mut self,
        entity: EntityId,
        observed: &KeySet,
        now: Tick,
    ) -> [Option<PageIndex>; SemanticDomain::COUNT] {
        for page_id in self.taken.into_iter().flatten() {
            let page = &self.pages[page_id as usize];
            self.registry
                .check_new_row(page, &self.markers[page.domain.index()]);
        }
        // Taken out: nothing is left to take back.
        std::mem::take(&mut self.taken).map(|page_id| {
            let page_id = page_id?;
            let page = &mut self.pages[page_id as usize];
            let row_index = page.entities.len() as u32;
            let markers = &self.markers[page.domain.index()];
            page.add_entity(entity, markers, observed, |_| now);
            Some(PageIndex { page_id, row_index })
        })
    }
}

impl Drop for NewRows<'_> {
    fn drop(&mut self) {
        for page_id in self.taken.into_iter().flatten() {
            self.pages[page_id as usize].drop_unfinished_row();
        }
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
