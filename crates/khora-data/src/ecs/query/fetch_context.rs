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

//! `FetchContext`: what a query's terms find their components with.

use crate::ecs::pages::page::ComponentPage;
use crate::ecs::{ComponentKey, SemanticDomain, Tick, World};

/// What a query's terms find their components with: the world, its pages and the ticks of the run.
///
/// A write carries the world's [`current_tick`](crate::ecs::World::current_tick);
/// the [`Changed`](super::Changed) terms compare against `since`.
#[derive(Debug, Clone, Copy)]
pub struct FetchContext<'s> {
    pub(crate) world: *const World,
    /// The world's page buffer, writable when a term writes.
    pub(crate) pages: *mut ComponentPage,
    pub(crate) page_count: usize,
    pub(crate) tick: Tick,
    pub(crate) since: Tick,
    pub(crate) writable: &'s [Writable],
}

impl FetchContext<'_> {
    /// Returns the page `page_id`, `None` if the world has none of that id.
    ///
    /// # Safety
    ///
    /// The world this context is of is borrowed.
    #[inline]
    pub(crate) unsafe fn page(&self, page_id: u32) -> Option<*mut ComponentPage> {
        let at = page_id as usize;
        // SAFETY: `at` is in bounds of the page buffer, checked here.
        (at < self.page_count).then(|| unsafe { self.pages.add(at) })
    }

    /// Returns whether `key` is observed, and its domain's change epoch.
    ///
    /// A key that is not a writable term gets a null epoch, which no write raises.
    pub(super) fn writable(&self, key: ComponentKey) -> (bool, *mut u64) {
        self.writable
            .iter()
            .find(|w| w.key == key)
            .map_or((false, std::ptr::null_mut()), |w| (w.observed, w.epoch))
    }
}

/// One writable term's key, whether some observer watches it, and the change
/// epoch of its domain, which a write through it raises.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Writable {
    pub(crate) key: ComponentKey,
    pub(crate) observed: bool,
    pub(crate) epoch: *mut u64,
}

impl Writable {
    /// Returns what a write to `key`'s component, of `domain`, notes in `world`.
    ///
    /// # Safety
    ///
    /// `world` is exclusively borrowed for as long as the epoch is written through.
    pub(crate) unsafe fn of(world: *mut World, key: ComponentKey, domain: SemanticDomain) -> Self {
        // SAFETY: the caller's contract; the reference ends before the epoch's place is taken.
        unsafe {
            Self {
                key,
                observed: (*world).is_observed(key),
                epoch: World::domain_epoch_slot(world, domain),
            }
        }
    }
}
