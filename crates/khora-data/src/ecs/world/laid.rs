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

//! The sheets laid on a world: photos of it, for it to go back to.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::clock::WorldClock;
use super::{RelayoutReport, World, WorldPhoto};
use crate::ecs::entity_store::EntityStore;
use crate::ecs::{ComponentKey, ComponentRegistry, ComponentVTable, Tick};

/// Source of the number of each sheet laid in this process.
static NEXT_SHEET: AtomicU64 = AtomicU64::new(1);

/// A sheet laid on a world: the photo taken then, by a number no other sheet has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetId(u64);

/// What wiping a sheet did beyond putting its photo back.
#[derive(Debug)]
pub struct WipedSheet {
    /// The sheet wiped, still laid.
    pub sheet: SheetId,
    /// What the photo's rows lost to the declared components edited since.
    pub relaid: Vec<RelayoutReport>,
}

/// One sheet laid on a world, with the world as it was then.
pub(super) struct LaidSheet {
    id: SheetId,
    photo: WorldPhoto,
}

impl LaidSheet {
    /// Returns the entities the photo holds.
    pub(super) fn entities(&self) -> &EntityStore {
        &self.photo.0.entities
    }
}

impl World {
    /// Lays a sheet: takes a photo of this world to come back to, and returns its number.
    ///
    /// See the book: concepts/saves.md, "Checkpoints".
    pub fn lay_sheet(&mut self) -> SheetId {
        let id = SheetId(NEXT_SHEET.fetch_add(1, Ordering::Relaxed));
        let photo = self.photo();
        self.laid.push(LaidSheet { id, photo });
        id
    }

    /// Puts this world back as it was when the sheet laid last was laid; `None` with none laid.
    ///
    /// The sheet stays laid, with nothing on it. An entity made since is gone and its id is
    /// never given again; one destroyed since is back under the id it had.
    pub fn wipe_sheet(&mut self) -> Option<WipedSheet> {
        // A slot an id was handed out for off the world, before the store is read.
        self.settle_reservations();
        let mut laid = self.laid.pop()?;
        let photo = &mut laid.photo.0;
        if !self.entities.is_one_with(&photo.entities) {
            let below = self.laid.iter().map(LaidSheet::entities);
            self.entities.put_back(&photo.entities, below);
        }
        self.identity.put_back(&photo.identity);
        let (mut former, changed) = self.storage.put_back(&mut photo.storage);
        let pending = pending_at(photo, &self.clock);
        let sheet = laid.id;
        self.laid.push(laid);

        for (page_id, written) in changed {
            self.note_page_changed(page_id);
            // The slot may have held another domain's page since.
            self.bump_domain_epoch(former.pages[page_id as usize].domain);
            for key in written {
                self.stamp_column(page_id, key);
            }
        }
        for (page_id, key, rows) in pending {
            // Whole at once: a level just made is pending from end to end.
            if rows.len() == self.storage.pages[page_id as usize].row_count() {
                self.stamp_column(page_id, key);
                continue;
            }
            for row in rows {
                self.stamp_row(page_id, key, row);
            }
        }
        self.returned_at = self.clock.tick;
        let relaid = self.declare_as(&mut former.registry);
        // Last: a component whose drop panics leaves the world whole.
        drop(former);
        Some(WipedSheet { sheet, relaid })
    }

    /// Keeps what changed since the sheet laid last, and forgets its photo; `None` with none laid.
    pub fn press_sheet(&mut self) -> Option<SheetId> {
        let laid = self.laid.pop()?;
        // Written only when there is something to free: it stays shared otherwise.
        if self.entities.has_parked() {
            self.entities
                .unpark(self.laid.iter().map(LaidSheet::entities));
        }
        Some(laid.id)
    }

    /// Returns the sheets laid on this world, the oldest first, each with its photo.
    pub fn laid_sheets(&self) -> impl DoubleEndedIterator<Item = (SheetId, &WorldPhoto)> {
        self.laid.iter().map(|laid| (laid.id, &laid.photo))
    }

    /// Returns the tick at which this world was last put back as a photo held it, or `Tick(0)`.
    ///
    /// What keeps something of the world's entities outside it forgets it
    /// when this is later than its own last run.
    pub fn returned_at(&self) -> Tick {
        self.returned_at
    }

    /// Brings the components of a photo put back to what `today`, the registry in use, says.
    ///
    /// Returns what each component laid out otherwise since lost.
    fn declare_as(&mut self, today: &mut ComponentRegistry) -> Vec<RelayoutReport> {
        if today.generation() == self.storage.registry.generation() {
            // What does not move the generation (roles, hints) is today's too.
            std::mem::swap(&mut self.storage.registry, today);
            return Vec::new();
        }
        self.storage.registry.go_on_from(today);
        let mut vtables: Vec<&ComponentVTable> = today.iter().collect();
        vtables.sort_by_key(|vtable| vtable.key);
        let mut relaid = Vec::new();
        for vtable in vtables {
            relaid.extend(self.declare_one_as(vtable));
        }
        relaid
    }

    /// Brings one component of a photo put back to `today`; returns what its rows lost, if any did.
    fn declare_one_as(&mut self, today: &ComponentVTable) -> Option<RelayoutReport> {
        let key = today.key;
        let Some(then) = self.storage.registry.vtable(key) else {
            self.storage.registry.insert(today.clone());
            return None;
        };
        let layout = today.columns.packed()?.clone();
        let same_layout = Arc::ptr_eq(&then.columns, &today.columns);
        let registry = &mut self.storage.registry;
        registry.set_script_role(key, today.script.clone());
        registry.set_declared_by(key, today.declared_by.clone());
        registry.set_field_hints(key, today.field_hints.clone());
        registry.set_provenance(key, today.provenance, today.resumable);
        let report = (!same_layout).then(|| self.relayout(key, layout));
        // Neither is refused: the component is declared in both.
        let moved = self.move_component_domain(key, today.domain);
        debug_assert!(moved.is_ok() && !matches!(report, Some(Err(_))));
        let report = report.and_then(Result::ok)?;
        (!report.dropped.is_empty() || !report.lost.is_empty()).then_some(report)
    }
}

/// Returns the rows of `photo` whose value some observer had not looked at yet then, and has
/// since, by page and component.
///
/// What that observer made of them is undone with the rest: it has to look again.
fn pending_at(photo: &World, now: &WorldClock) -> Vec<(u32, ComponentKey, Vec<usize>)> {
    let ran_since = now.last_seen.iter().filter_map(|(observer, seen)| {
        let then = photo.observer_last_seen(*observer);
        (*seen > then).then_some(then)
    });
    let Some(since) = ran_since.min() else {
        return Vec::new();
    };
    let mut pending = Vec::new();
    for (page_id, page) in photo.storage.pages.iter().enumerate() {
        for (key, ticks) in &page.ticks {
            if ticks.summary <= since || !now.observed.contains(key) {
                continue;
            }
            let rows = 0..page.row_count();
            let rows =
                rows.filter(|row| ticks.changed_since(*row, since) && page.holds(*key, *row));
            let rows: Vec<usize> = rows.collect();
            if !rows.is_empty() {
                pending.push((page_id as u32, *key, rows));
            }
        }
    }
    pending
}
