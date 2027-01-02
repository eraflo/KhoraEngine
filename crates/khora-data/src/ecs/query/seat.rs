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

//! `Seat`: where a joined term last found its component, kept from one entity to the next.

use super::FetchContext;
use crate::ecs::entity::EntityMetadata;
use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{Component, SemanticDomain, World};
use std::any::TypeId;

/// Where a joined term last found its component: entities met in turn are mostly of one page.
pub struct Seat<C> {
    /// The component's domain, `None` while the world does not know it.
    domain: Option<SemanticDomain>,
    /// The page `found` is of; no page has the id `u32::MAX`.
    page: u32,
    found: Option<C>,
}

impl<C> Seat<C> {
    /// Returns the seat of component `T` in `world`, on no page yet.
    pub(crate) fn of<T: Component>(world: &World) -> Self {
        Self {
            domain: world.storage.registry.get_domain(TypeId::of::<T>()),
            page: u32::MAX,
            found: None,
        }
    }

    /// Returns what `find` found on the page of the entity's row, and that row.
    ///
    /// `None` when the entity has no row in the component's domain. `find` runs only when the
    /// entity's page is not the last one's.
    ///
    /// # Safety
    ///
    /// `ctx` is that of a running query, whose world `metadata` is of.
    #[inline]
    pub(crate) unsafe fn on_page_of(
        &mut self,
        metadata: &EntityMetadata,
        ctx: &FetchContext<'_>,
        find: impl FnOnce(*mut ComponentPage) -> C,
    ) -> Option<(&C, usize)> {
        let at = metadata.locations.get(self.domain?)?;
        if at.page_id != self.page {
            // SAFETY: the caller's contract.
            self.found = unsafe { ctx.page(at.page_id) }.map(find);
            self.page = at.page_id;
        }
        Some((self.found.as_ref()?, at.row_index as usize))
    }
}
