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

//! Adding, removing, reading and writing one entity's components.

use std::any::TypeId;

use khora_core::ecs::entity::EntityId;

use super::World;
use crate::ecs::query::{Cells, FetchContext, Writable, WritableCells};
use crate::ecs::{pages::page::PageIndex, Component, ComponentKey, Mut, SemanticDomain, Tick};

/// Errors that can occur when adding a component to an entity.
#[derive(Debug, PartialEq, Eq)]
pub enum AddComponentError {
    /// The specified entity does not exist or is not alive.
    EntityNotFound,
    /// The specified component type is not registered in the ECS.
    ComponentNotRegistered,
    /// The entity already has a component of the specified type.
    ComponentAlreadyExists,
}

/// Errors that can occur when removing a single component from an entity.
#[derive(Debug, PartialEq, Eq)]
pub enum RemoveComponentError {
    /// The specified entity does not exist or is not alive.
    EntityNotFound,
    /// The specified component type is not registered in the ECS.
    ComponentNotRegistered,
    /// The entity does not currently have a component of the specified type.
    ComponentNotPresent,
}

impl World {
    /// Registers component type `T` in `domain`, which decides the pages that store it.
    ///
    /// Registering a type again in the domain it already has changes nothing.
    ///
    /// # Panics
    ///
    /// If the type is already registered in another domain (its stored values
    /// would be hidden), or another Rust type has its short name.
    /// [`try_register_component`](Self::try_register_component) returns the error instead.
    pub fn register_component<T: Component>(&mut self, domain: SemanticDomain) {
        if let Err(error) = self.try_register_component::<T>(domain) {
            panic!("{error}");
        }
    }

    /// Adds `component` to an entity, migrating its row of that domain to a matching page.
    ///
    /// Returns the old row it left behind, if it migrated; compaction reclaims
    /// it. A marker, a component with nothing in it, is put on the row where it is.
    ///
    /// # Errors
    ///
    /// [`AddComponentError`] if the entity is not alive, the type is not
    /// registered, or the entity already holds one.
    pub fn add_component<C: Component>(
        &mut self,
        entity_id: EntityId,
        component: C,
    ) -> Result<Option<PageIndex>, AddComponentError> {
        // Pushed through the component's own column hook: the column is a
        // `Vec<C>` for AoS but a `FieldSoaColumn<C>` for field-SoA.
        self.attach(entity_id, ComponentKey::of::<C>(), |column| {
            component.push_into_column(column)
        })
    }

    /// Removes component `C` from an entity, keeping every other component it holds.
    ///
    /// Returns the old row it left behind, as [`add_component`](Self::add_component)
    /// does. Unlike [`remove_component_domain`](Self::remove_component_domain),
    /// the entity's other components of the same domain stay.
    ///
    /// # Errors
    ///
    /// [`RemoveComponentError`] if the entity is not alive, the type is not
    /// registered, or the entity does not hold one.
    pub fn remove_component<C: Component>(
        &mut self,
        entity_id: EntityId,
    ) -> Result<Option<PageIndex>, RemoveComponentError> {
        self.detach(entity_id, ComponentKey::of::<C>())
    }

    /// Removes every component of `C`'s domain from an entity, moving no row.
    ///
    /// The row left behind is returned and waits for compaction. `None` if the
    /// entity is not alive or holds nothing in that domain.
    pub fn remove_component_domain<C: Component>(
        &mut self,
        entity_id: EntityId,
    ) -> Option<PageIndex> {
        let domain = self.storage.registry.get_domain(TypeId::of::<C>())?;
        let location = self
            .entities
            .get_metadata_mut(entity_id)?
            .locations
            .get(domain)?;
        self.leave_row(entity_id, domain, location, None);
        Some(location)
    }

    /// Returns a [`Mut`] guard over an entity's component `T`, stamping the row on its first write.
    ///
    /// `None` if the entity is not alive or does not hold the component.
    pub fn get_mut<T: Component>(&mut self, entity_id: EntityId) -> Option<Mut<'_, T>> {
        let [guard] = self.get_many_mut([entity_id]);
        guard
    }

    /// Returns one [`Mut`] guard over component `T` per entity of `ids`, all held at once.
    ///
    /// An entry is `None` if its entity is not alive or lacks the component.
    /// If two ids reach the same value, every entry is `None`.
    pub fn get_many_mut<T: Component, const N: usize>(
        &mut self,
        ids: [EntityId; N],
    ) -> [Option<Mut<'_, T>>; N] {
        let mut results: [Option<Mut<'_, T>>; N] = std::array::from_fn(|_| None);

        let Some(domain) = self.storage.registry.get_domain(TypeId::of::<T>()) else {
            return results;
        };
        let located = ids.map(|id| match self.entities.get(id.index as usize) {
            Some((stored, Some(metadata))) if *stored == id => metadata.locations.get(domain),
            _ => None,
        });
        // Two guards over one row would alias.
        let twice =
            |(i, at): (usize, &Option<PageIndex>)| at.is_some() && located[i + 1..].contains(at);
        if located.iter().enumerate().any(twice) {
            return results;
        }

        let key = ComponentKey::of::<T>();
        let (tick, page_count) = (self.clock.tick, self.storage.pages.len());
        // Pages are reached through the buffer's pointer, never a reference to one, which the
        // next would end: the guards note their writes through it.
        let pages = self.storage.pages.as_mut_ptr();
        // SAFETY: the world is exclusively borrowed for as long as the guards live, which share
        // the epoch and write it one at a time.
        let writable = [unsafe { Writable::of(self, key, domain) }];
        let ctx = FetchContext {
            world: self,
            pages,
            page_count,
            tick,
            since: Tick::default(),
            writable: &writable,
        };
        for (guard, at) in results.iter_mut().zip(located) {
            // SAFETY: the page is one of the exclusively borrowed world, no row moves while the
            // guards live, and every row is another (checked above).
            *guard = at.and_then(|at| unsafe {
                let page = ctx.page(at.page_id)?;
                WritableCells::of(page, &ctx).guard(at.row_index as usize, tick)
            });
        }
        results
    }

    /// Returns a reference to an entity's component `T`.
    ///
    /// `None` if the entity is not alive, does not hold the component, or
    /// stores it field-SoA; [`clone_component`](Self::clone_component) reads any layout.
    pub fn get<T: Component>(&self, entity_id: EntityId) -> Option<&T> {
        let (id_in_world, metadata_opt) = self.entities.get(entity_id.index as usize)?;
        if id_in_world.generation != entity_id.generation {
            return None;
        }
        let metadata = metadata_opt.as_ref()?;

        let domain = self.storage.registry.get_domain(TypeId::of::<T>())?;
        let location = metadata.locations.get(domain)?;

        let page = self.storage.pages.get(location.page_id as usize)?;

        // SAFETY: the page is one of the world, borrowed for as long as the value is.
        unsafe {
            let value = Cells::read(page).at(location.row_index as usize)?;
            Some(&*value)
        }
    }

    /// Returns a copy of an entity's component `T`, whatever its layout.
    ///
    /// A field-SoA column holds no contiguous `T` to lend. `None` if the
    /// entity is not alive or lacks the component.
    pub fn clone_component<T: Component>(&self, entity_id: EntityId) -> Option<T> {
        let (id_in_world, metadata_opt) = self.entities.get(entity_id.index as usize)?;
        if id_in_world.generation != entity_id.generation {
            return None;
        }
        let metadata = metadata_opt.as_ref()?;
        let domain = self.storage.registry.get_domain(TypeId::of::<T>())?;
        let location = metadata.locations.get(domain)?;
        let page = self.storage.pages.get(location.page_id as usize)?;
        let (column, at) = page.cell(ComponentKey::of::<T>(), location.row_index as usize)?;
        Some(T::clone_from_column(column, at))
    }

    /// Writes an entity's component `T` by value, whatever its layout, and stamps the row.
    ///
    /// Returns `false`, writing nothing, if the entity is not alive or lacks the component.
    pub fn set_component<T: Component>(&mut self, entity_id: EntityId, value: T) -> bool {
        let Some((id_in_world, metadata_opt)) = self.entities.get(entity_id.index as usize) else {
            return false;
        };
        if id_in_world.generation != entity_id.generation {
            return false;
        }
        let Some(metadata) = metadata_opt.as_ref() else {
            return false;
        };
        let Some(domain) = self.storage.registry.get_domain(TypeId::of::<T>()) else {
            return false;
        };
        let Some(location) = metadata.locations.get(domain) else {
            return false;
        };
        let Some(page) = self.storage.pages.get_mut(location.page_id as usize) else {
            return false;
        };
        let row = location.row_index as usize;
        let Some((column, at)) = page.cell_mut(ComponentKey::of::<T>(), row) else {
            return false;
        };
        value.set_in_column(column, at);
        self.stamp_row(
            location.page_id,
            ComponentKey::of::<T>(),
            location.row_index as usize,
        );
        true
    }

    /// Runs `f` over every field-SoA column of component `T`, one page at a time.
    ///
    /// Each [`FieldSoaColumn`](crate::ecs::FieldSoaColumn) has contiguous
    /// per-field `f32` lanes, for SIMD kernels; every row of a column handed
    /// out counts as written. Pages whose `T` column is not field-SoA are skipped.
    pub fn for_each_soa_column_mut<T: crate::ecs::SoaLayout>(
        &mut self,
        mut f: impl FnMut(&mut crate::ecs::FieldSoaColumn<T>),
    ) {
        let type_id = TypeId::of::<T>();
        let key = ComponentKey::Rust(type_id);
        for page_id in 0..self.storage.pages.len() {
            let page = &mut self.storage.pages[page_id];
            let rows = page.row_count();
            let handed = match page.columns.get_mut(&key).and_then(|column| {
                column
                    .as_any_mut()
                    .downcast_mut::<crate::ecs::FieldSoaColumn<T>>()
            }) {
                Some(soa) => {
                    f(soa);
                    true
                }
                None => false,
            };
            // Every row handed out may have been written.
            if handed && rows > 0 {
                self.stamp_column(page_id as u32, key);
            }
        }
    }
}
