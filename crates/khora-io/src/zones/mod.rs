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

//! The zones a game opened: their levels, what each kept once left, and the travellers met.
//!
//! A [`SceneLoadHub`](crate::scene_loads::SceneLoadHub) opens and closes them.
//! See the book: concepts/zones.md.

mod known;
mod refused;
mod state;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;
use khora_core::sync::LockExt;
use khora_data::ecs::{DetachedZone, World};
use khora_data::scene::loading::LoadTicket;
use khora_data::scene::{
    FrozenStamps, Prepared, StampRevisions, StampSource, ZoneSheet, ZoneSheetRequest,
};

pub(crate) use known::Zones;
use known::{OpenZone, Opening};

pub use refused::ZoneRefused;
pub use state::{ZoneStage, ZoneState};

/// The zones of a world, open, being opened or left.
///
/// Its lock is a leaf: held only to look up, note or take, never while the world is reached.
#[derive(Default)]
pub struct ZoneHub {
    // Whole after every write: read through the poison.
    state: Mutex<State>,
}

impl ZoneHub {
    /// Returns every zone the game opened, in the order of their names.
    pub fn states(&self) -> Vec<ZoneState> {
        self.known().states()
    }

    /// Returns the zones as they are now, for a checkpoint to put back.
    pub(crate) fn known(&self) -> Zones {
        self.state.lock_recovered().zones.clone()
    }

    /// Refuses the opening of `level` as `zone` where it is there, or kept over another level.
    pub(crate) fn check(&self, zone: ZoneId, level: AssetUUID) -> Result<(), ZoneRefused> {
        self.state.lock_recovered().zones.check(zone, level)
    }

    /// Notes that `zone` is being opened from `level` by the load of ticket `ticket`.
    pub(crate) fn begin(&self, zone: ZoneId, level: AssetUUID, ticket: LoadTicket) {
        let opening = Opening {
            ticket,
            level,
            file: None,
            sheet: None,
        };
        let mut state = self.state.lock_recovered();
        state.zones.opening.insert(zone, opening);
    }

    /// Forgets the opening of ticket `ticket`, landed or withdrawn, if it is one.
    pub(crate) fn end(&self, ticket: LoadTicket) {
        let mut state = self.state.lock_recovered();
        let ended = state
            .zones
            .opening
            .extract_if(.., |_, o| o.ticket == ticket);
        let ended: Vec<_> = ended.collect();
        drop(state);
        drop(ended);
    }

    /// Returns the ticket of the opening of `zone`, if it is being opened.
    pub(crate) fn opening(&self, zone: ZoneId) -> Option<LoadTicket> {
        let state = self.state.lock_recovered();
        state.zones.opening.get(&zone).map(|opening| opening.ticket)
    }

    /// Returns whether `zone`, left, is still held whole.
    pub(crate) fn is_whole(&self, zone: ZoneId) -> bool {
        self.state.lock_recovered().whole.contains_key(&zone)
    }

    /// Returns what `zone` kept when it was left, and the travellers met.
    pub(crate) fn kept(&self, zone: ZoneId) -> (Option<Arc<ZoneSheet>>, BTreeSet<PersistentId>) {
        let state = self.state.lock_recovered();
        let sheet = state.zones.closed.get(&zone).cloned();
        (sheet, state.zones.met.clone())
    }

    /// Notes the file of the level that the opening of ticket `ticket` read, and the sheet
    /// it was prepared over.
    pub(crate) fn note_read(
        &self,
        ticket: LoadTicket,
        file: Arc<SceneFile>,
        sheet: Option<Arc<ZoneSheet>>,
    ) {
        let mut state = self.state.lock_recovered();
        let mut openings = state.zones.opening.values_mut();
        let former = openings
            .find(|opening| opening.ticket == ticket)
            .map(|opening| {
                let sheet = std::mem::replace(&mut opening.sheet, sheet);
                (opening.file.replace(file), sheet)
            });
        drop(state);
        drop(former);
    }

    /// Returns whether `prepared` opens `zone` as it is to open now: over the sheet it has,
    /// without the travellers met.
    pub(crate) fn suits(&self, zone: ZoneId, prepared: &Prepared) -> bool {
        let state = self.state.lock_recovered();
        state.zones.is_over_its_sheet(zone) && prepared.opens(zone, &state.zones.met)
    }

    /// Notes the travellers of `world`: none of them is brought by a level again.
    pub(crate) fn meet(&self, world: &World) {
        let travellers = world.travellers();
        let mut state = self.state.lock_recovered();
        let travellers = travellers.into_iter().map(|(_, known)| known);
        state.zones.met.extend(travellers);
    }

    /// Notes that `zone`, just landed in `world`, is open; it becomes the active one if it is
    /// alone and the game has none.
    pub(crate) fn open(&self, world: &mut World, zone: ZoneId) {
        self.meet(world);
        let mut state = self.state.lock_recovered();
        let Zones {
            open,
            closed,
            opening,
            ..
        } = &mut state.zones;
        let opened = opening.remove(&zone);
        let sheet = closed.remove(&zone);
        let is_alone = open.is_empty();
        // One a load read nothing for was put back whole: it notes its file itself.
        if let Some(Opening {
            level,
            file: Some(file),
            ..
        }) = opened
        {
            open.push(OpenZone { zone, level, file });
        }
        drop(state);
        drop(sheet);
        if is_alone && world.active_zone().is_none() {
            world.set_active_zone(Some(zone));
        }
    }

    /// Puts `zone` back in `world` as it was left, when it is held whole and still fits it.
    ///
    /// One that does not is let go of: its sheet has what was done in it.
    pub(crate) fn put_back_whole(
        &self,
        world: &mut World,
        zone: ZoneId,
        revisions: &StampRevisions,
    ) -> bool {
        let mut state = self.state.lock_recovered();
        let whole = state.whole.remove(&zone);
        drop(state);
        let Some(whole) = whole else {
            return false;
        };
        let zone_out = whole.zone;
        // Its imprints stand on the revisions of when it was left.
        let refused = if whole.revision == revisions.generation() {
            world.put_zone_in(zone_out).err()
        } else {
            Some(zone_out)
        };
        if let Some(refused) = refused {
            world.forget_zone(refused);
            return false;
        }
        let mut state = self.state.lock_recovered();
        if let Some(opening) = state.zones.opening.get_mut(&zone) {
            opening.file = Some(whole.file);
        }
        drop(state);
        self.open(world, zone);
        true
    }

    /// Takes `zone` out of `world`, its travellers let off, and returns its sheet to write.
    ///
    /// `None` for a zone not open. The active zone, if it was, is the oldest still open.
    pub(crate) fn close(
        &self,
        world: &mut World,
        zone: ZoneId,
        revisions: &StampRevisions,
        stamps: Arc<dyn StampSource + Send + Sync>,
    ) -> Option<ZoneSheetRequest> {
        let mut state = self.state.lock_recovered();
        let open = &mut state.zones.open;
        let place = open.iter().position(|open| open.zone == zone)?;
        let OpenZone { level, file, .. } = open.remove(place);
        let oldest = open.first().map(|open| open.zone);
        drop(state);

        world.let_travellers_off(zone);
        self.meet(world);
        if world.active_zone() == Some(zone) {
            world.set_active_zone(oldest);
        }
        let left = world.take_zone_out(zone);
        let entities = left.len();
        let stamps = Arc::new(FrozenStamps::of(revisions, stamps));
        let sheet = Arc::new(ZoneSheet::of(&left, level, Arc::clone(&file), stamps));
        let whole = Whole {
            zone: left,
            sheet: Arc::clone(&sheet),
            file,
            revision: revisions.generation(),
        };
        let mut state = self.state.lock_recovered();
        state.zones.closed.insert(zone, Arc::clone(&sheet));
        state.whole.insert(zone, whole);
        Some(ZoneSheetRequest {
            zone,
            entities,
            sheet,
        })
    }

    /// Lets go of the zones held whole whose sheet is written, but those being opened again.
    pub(crate) fn release_written(&self, world: &mut World) {
        let mut state = self.state.lock_recovered();
        let State { zones, whole } = &mut *state;
        let is_done = |zone: &ZoneId, whole: &mut Whole| {
            whole.sheet.is_written() && !zones.opening.contains_key(zone)
        };
        let done: Vec<Whole> = whole.extract_if(is_done).map(|(_, whole)| whole).collect();
        drop(state);
        forget(world, done);
    }

    /// Forgets every zone of `world` and the travellers met; those being opened still open.
    ///
    /// Call it when `world` becomes another level by other means than a load filed. What is
    /// in the zones stays, as of none that is known.
    pub fn forget_all(&self, world: &mut World) {
        let mut state = self.state.lock_recovered();
        let opening = std::mem::take(&mut state.zones.opening);
        let forgotten = Zones {
            opening,
            ..Zones::default()
        };
        let forgotten = std::mem::replace(&mut state.zones, forgotten);
        let whole = std::mem::take(&mut state.whole);
        drop(state);
        drop(forgotten);
        world.set_active_zone(None);
        forget(world, whole.into_values());
    }

    /// Puts the zones back as `then` has them, and returns those left since, held whole:
    /// to forget once the world went back too.
    ///
    /// `is_pending` says which loads are in flight: an opening filed since, not landed, stays,
    /// but of a zone that is there then, or was kept over another level.
    pub(crate) fn go_back(
        &self,
        mut then: Zones,
        is_pending: impl Fn(LoadTicket) -> bool,
    ) -> LeftSince {
        then.opening.retain(|_, opening| is_pending(opening.ticket));
        let mut state = self.state.lock_recovered();
        let State { zones, whole } = &mut *state;
        for (zone, opening) in std::mem::take(&mut zones.opening) {
            if is_pending(opening.ticket) && then.check(zone, opening.level).is_ok() {
                then.opening.insert(zone, opening);
            }
        }
        let undone = std::mem::replace(zones, then);
        let is_left_since = |zone: &ZoneId, whole: &mut Whole| {
            let kept = zones.closed.get(zone);
            !kept.is_some_and(|kept| Arc::ptr_eq(kept, &whole.sheet))
        };
        let since = whole.extract_if(is_left_since);
        let since: Vec<Whole> = since.map(|(_, whole)| whole).collect();
        drop(state);
        drop(undone);
        LeftSince(since)
    }
}

/// The zones left since a checkpoint gone back to, still held whole.
#[must_use]
pub(crate) struct LeftSince(Vec<Whole>);

impl LeftSince {
    /// Drops them, their ids given back to `world`.
    pub(crate) fn forget(self, world: &mut World) {
        forget(world, self.0);
    }
}

/// What the lock holds.
#[derive(Default)]
struct State {
    zones: Zones,
    /// The zones left whose sheet is not written yet, or that are being opened again.
    whole: HashMap<ZoneId, Whole>,
}

/// A zone left, held as it was.
struct Whole {
    zone: DetachedZone,
    sheet: Arc<ZoneSheet>,
    /// The level's file, as the zone was opened from it.
    file: Arc<SceneFile>,
    /// The generation of the stamps' revisions when it was left.
    revision: u64,
}

/// Drops `zones`, their ids given back to `world`.
fn forget(world: &mut World, zones: impl IntoIterator<Item = Whole>) {
    for whole in zones {
        world.forget_zone(whole.zone);
    }
}
