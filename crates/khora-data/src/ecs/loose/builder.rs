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

//! Building the pages of entities that no world holds yet.

use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;

use super::LooseRows;
use crate::ecs::component_types::component_key::KeySet;
use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::pages::split_signature::SplitSignature;
use crate::ecs::{ComponentKey, ComponentPage, ComponentRegistry, NewRows, SemanticDomain, Tick};

/// Builds [`LooseRows`] a row at a time, from a world's components alone.
pub(crate) struct RowsBuilder<'r> {
    registry: &'r ComponentRegistry,
    pages: Vec<ComponentPage>,
    /// The page of each signature, per domain by [`SemanticDomain::index`].
    of_signature: [HashMap<Vec<ComponentKey>, u32>; SemanticDomain::COUNT],
    rows: Vec<(EntityId, DomainLocations)>,
    /// Where each entity is in `rows`.
    place: HashMap<EntityId, usize>,
}

impl<'r> RowsBuilder<'r> {
    /// Returns a builder of the rows of `entities`, which hold none yet.
    pub(crate) fn new(
        registry: &'r ComponentRegistry,
        entities: impl IntoIterator<Item = EntityId>,
    ) -> Self {
        let held_by = |entity| (entity, DomainLocations::default());
        let rows: Vec<_> = entities.into_iter().map(held_by).collect();
        let place = rows
            .iter()
            .enumerate()
            .map(|(at, (entity, _))| (*entity, at));
        Self {
            registry,
            pages: Vec::new(),
            of_signature: Default::default(),
            place: place.collect(),
            rows,
        }
    }

    /// Gives `entity`, one of the builder's, the components `signature`, `push` writing one
    /// value for each.
    ///
    /// They are registered, sorted, each there once, and of domains it has no row in yet.
    pub(crate) fn add(
        &mut self,
        entity: EntityId,
        signature: impl IntoIterator<Item = ComponentKey>,
        push: impl FnOnce(&mut NewRows<'_>),
    ) {
        let place = self.place.get(&entity).copied();
        let split = SplitSignature::of(self.registry, signature);
        let (Some(place), Some(split)) = (place, split) else {
            debug_assert!(false, "{entity:?} or a component is not known");
            return;
        };
        let mut taken = [None; SemanticDomain::COUNT];
        for domain in split.domains() {
            let page_id = self.page_of(domain, &split.columns[domain.index()]);
            taken[domain.index()] = Some(page_id);
            for &key in &split.markers[domain.index()] {
                self.pages[page_id as usize].make_marker(key, self.registry);
            }
        }
        let mut rows = NewRows::new(&mut self.pages, taken, &split.markers, self.registry);
        push(&mut rows);
        // Stamped as they land, by the world's clock.
        let placed = rows.complete(entity, &KeySet::default(), Tick::default());
        for domain in split.domains() {
            if let Some(at) = placed[domain.index()] {
                self.rows[place].1.insert(domain, at);
            }
        }
    }

    /// Returns the rows added.
    pub(crate) fn finish(self) -> LooseRows {
        LooseRows {
            pages: (0..).zip(self.pages).collect(),
            rows: self.rows,
        }
    }

    /// Returns the page of `domain` for the rows of `signature`, made if needed.
    fn page_of(&mut self, domain: SemanticDomain, signature: &[ComponentKey]) -> u32 {
        let of_signature = &mut self.of_signature[domain.index()];
        if let Some(page_id) = of_signature.get(signature) {
            return *page_id;
        }
        let page_id = self.pages.len() as u32;
        let columns = self.registry.create_columns_for_signature(signature);
        let keys = signature.to_vec();
        self.pages
            .push(ComponentPage::new(domain, PageGroup::Game, keys, columns));
        of_signature.insert(signature.to_vec(), page_id);
        page_id
    }
}
