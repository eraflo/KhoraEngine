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

//! Projecting the components scripts read: a typed copy of each, read by
//! entity without the `World`.

use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;
use khora_core::script::{
    ColumnSnapshot, ComponentName, ComponentProjection, ProjectedComponent, ScriptValue,
};

use super::World;
use crate::ecs::{ComponentKey, Tick};
use crate::scene::component_registration::registration_for;

/// A component a program runs, a behavior or a system, and the module that declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BehaviorComponent<'w> {
    /// The component.
    pub key: ComponentKey,
    /// The module that declares the behavior, relative to the script root.
    pub module: &'w str,
    /// The behavior's name — the component's.
    pub name: &'w str,
}

impl World {
    /// Returns every registered component a program runs, in the order they run.
    ///
    /// A [`ScriptRole::Behavior`](crate::ecs::ScriptRole::Behavior) or
    /// [`ScriptRole::System`](crate::ecs::ScriptRole::System), ordered by
    /// module, then place in it, then name.
    pub fn behavior_components(&self) -> Vec<BehaviorComponent<'_>> {
        let mut behaviors: Vec<(u32, BehaviorComponent<'_>)> = self
            .components()
            .iter()
            .filter_map(|vtable| {
                let (module, order) = vtable.script.as_ref()?.runs()?;
                Some((
                    order,
                    BehaviorComponent {
                        key: vtable.key,
                        module,
                        name: &vtable.name,
                    },
                ))
            })
            .collect();
        behaviors.sort_by(|(a_order, a), (b_order, b)| {
            (a.module, a_order, a.name).cmp(&(b.module, b_order, b.name))
        });
        behaviors
            .into_iter()
            .map(|(_, behavior)| behavior)
            .collect()
    }

    /// Returns a typed copy of every page column holding a component of `names`, indexed by holder.
    ///
    /// Rows a migration left behind are not holders. A name no component has,
    /// or that nobody holds, is projected empty rather than left out.
    pub fn project_components(&self, names: &[ComponentName]) -> ComponentProjection {
        ComponentProjection::new(
            names
                .iter()
                .map(|name| self.project_component(name))
                .collect(),
        )
    }

    fn project_component(&self, name: &ComponentName) -> ProjectedComponent {
        let empty = || ProjectedComponent::new(name.clone(), Vec::new(), HashMap::new(), None);
        let registry = &self.storage.registry;
        let Some(key) = registry.key_named(name.as_str()) else {
            return empty();
        };
        let Some(vtable) = registry.vtable(key) else {
            return empty();
        };
        let mut columns: Vec<Box<dyn ColumnSnapshot>> = Vec::new();
        let mut index = HashMap::new();
        for (page_id, page) in self.storage.pages.iter().enumerate() {
            let Some(column) = page.columns.get(&key) else {
                continue;
            };
            let holders: Vec<(EntityId, usize)> = page
                .entities
                .iter()
                .enumerate()
                .filter(|&(row, &entity)| self.holds_at(entity, vtable.domain, page_id, row))
                .map(|(row, &entity)| (entity, row))
                .collect();
            if holders.is_empty() {
                continue;
            }
            let at = columns.len() as u32;
            columns.push(vtable.columns.snapshot(column.as_ref()));
            for (entity, row) in holders {
                index.insert(entity, (at, row as u32));
            }
        }
        ProjectedComponent::new(name.clone(), columns, index, default_row(self, key))
    }

    /// Returns every live row of declared component `key`, as its entity and its fields by name.
    pub fn declared_rows(&self, key: ComponentKey) -> Vec<(EntityId, Vec<(String, ScriptValue)>)> {
        let registry = &self.storage.registry;
        let Some(vtable) = registry.vtable(key) else {
            return Vec::new();
        };
        let Some(layout) = vtable.columns.packed() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (page_id, page) in self.storage.pages.iter().enumerate() {
            let Some(column) = page.columns.get(&key) else {
                continue;
            };
            for (row, &entity) in page.entities.iter().enumerate() {
                if !self.holds_at(entity, vtable.domain, page_id, row) {
                    continue;
                }
                let fields = layout
                    .fields()
                    .iter()
                    .enumerate()
                    .map(|(slot, field)| {
                        let value = vtable
                            .columns
                            .read_field(column.as_ref(), row, slot)
                            .unwrap_or_else(|| field.default.clone());
                        (field.name.clone(), value)
                    })
                    .collect();
                rows.push((entity, fields));
            }
        }
        rows
    }

    /// Returns every entity holding component `key`, without reading its values.
    pub fn holders(&self, key: ComponentKey) -> Vec<EntityId> {
        self.holders_written(key, None)
    }

    /// Returns every entity holding component `key` written after `since`, without reading its values.
    ///
    /// A row whose write the world cannot rule out is returned; `Tick(0)`
    /// returns every holder.
    pub fn holders_changed_since(&self, key: ComponentKey, since: Tick) -> Vec<EntityId> {
        self.holders_written(key, Some(since))
    }

    /// Returns every entity whose row of `key` page `page_id` holds, orphan rows left out.
    pub(crate) fn page_holders(&self, key: ComponentKey, page_id: usize) -> Vec<EntityId> {
        let Some(domain) = self
            .storage
            .registry
            .vtable(key)
            .map(|vtable| vtable.domain)
        else {
            return Vec::new();
        };
        let Some(page) = self.storage.pages.get(page_id) else {
            return Vec::new();
        };
        if !page.columns.contains_key(&key) {
            return Vec::new();
        }
        page.entities
            .iter()
            .enumerate()
            .filter(|&(row, &entity)| self.holds_at(entity, domain, page_id, row))
            .map(|(_, &entity)| entity)
            .collect()
    }

    /// Returns every entity holding `key`, only those written after `since` when given.
    fn holders_written(&self, key: ComponentKey, since: Option<Tick>) -> Vec<EntityId> {
        let Some(domain) = self
            .storage
            .registry
            .vtable(key)
            .map(|vtable| vtable.domain)
        else {
            return Vec::new();
        };
        let mut holders = Vec::new();
        for (page_id, page) in self.storage.pages.iter().enumerate() {
            if !page.columns.contains_key(&key) {
                continue;
            }
            let ticks = since.and_then(|since| Some((page.ticks.get(&key)?, since)));
            if ticks.is_some_and(|(ticks, since)| ticks.summary <= since) {
                continue;
            }
            holders.extend(
                page.entities
                    .iter()
                    .enumerate()
                    .filter(|&(row, _)| {
                        ticks.is_none_or(|(ticks, since)| ticks.changed_since(row, since))
                    })
                    .filter(|&(row, &entity)| self.holds_at(entity, domain, page_id, row))
                    .map(|(_, &entity)| entity),
            );
        }
        holders
    }

    /// Returns `entity`'s row of declared component `key`, its fields by name.
    pub fn declared_row(
        &self,
        entity: EntityId,
        key: ComponentKey,
    ) -> Option<Vec<(String, ScriptValue)>> {
        let row = self.row(entity, key)?;
        let layout = row.vtable().columns.packed()?;
        Some(
            layout
                .fields()
                .iter()
                .enumerate()
                .map(|(slot, field)| {
                    (
                        field.name.clone(),
                        row.field(slot).unwrap_or_else(|| field.default.clone()),
                    )
                })
                .collect(),
        )
    }

    /// Returns whether `row` of page `page_id` is `entity`'s live row in `domain`.
    ///
    /// A row of several domains can be live in some and not in others: the
    /// entity gave up those, and their columns hold what is not its own any more.
    pub(crate) fn holds_at(
        &self,
        entity: EntityId,
        domain: crate::ecs::SemanticDomain,
        page_id: usize,
        row: usize,
    ) -> bool {
        match self.entities.get(entity.index as usize) {
            Some((id, Some(metadata))) if *id == entity => {
                metadata.locations.get(&domain).is_some_and(|location| {
                    location.page_id as usize == page_id && location.row_index as usize == row
                })
            }
            _ => false,
        }
    }
}

/// Returns component `key`'s default as a script reads it, from its registration or its layout.
fn default_row(world: &World, key: ComponentKey) -> Option<khora_core::script::ScriptValue> {
    match key {
        ComponentKey::Rust(type_id) => {
            registration_for(type_id).and_then(|reg| (reg.script_default)())
        }
        ComponentKey::Declared(_) => {
            let layout = world.storage.registry.vtable(key)?.columns.packed()?;
            Some(khora_core::script::ScriptValue::Struct(
                layout
                    .fields()
                    .iter()
                    .map(|field| (field.name.clone(), field.default.clone()))
                    .collect(),
            ))
        }
    }
}
