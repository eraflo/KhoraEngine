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
mod tidying;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::event::Channel;
use khora_core::scene::SceneFile;
use khora_core::sync::LockExt;
use khora_data::ecs::{DetachedZone, EntityDirectory, World};
use khora_data::scene::loading::LoadTicket;
use khora_data::scene::{
    Away, FrozenStamps, GameZones, OpenZone, Prepared, SaveSections, SleepSweep, StampRevisions,
    StampSource, ZoneSheet, ZoneSheetRequest,
};

use known::Opening;
pub(crate) use known::Zones;
use tidying::Tidying;

pub use refused::ZoneRefused;
pub use state::{ZoneStage, ZoneState};

/// The zones of a world, open, being opened or left.
///
/// Its lock is a leaf: held only to look up, note or take, never while the world is reached.
#[derive(Default)]
pub struct ZoneHub {
    // Whole after every write: read through the poison.
    state: Mutex<State>,
    /// Reached with the lock let go: a section's values are the game's own code.
    sections: SaveSections,
}

impl ZoneHub {
    /// Returns every zone the game opened, in the order of their names.
    pub fn states(&self) -> Vec<ZoneState> {
        self.state.lock_recovered().zones.states()
    }

    /// Returns what the game keeps outside its world, saved and gone back to with its zones.
    pub fn sections(&self) -> &SaveSections {
        &self.sections
    }

    /// Returns the zones and the sections as they are now, for a checkpoint to put back.
    pub(crate) fn known(&self) -> Zones {
        let mut zones = self.state.lock_recovered().zones.clone();
        zones.game.sections = self.sections.now();
        zones
    }

    /// Returns the zones and the sections a save of the game is given.
    pub(crate) fn game(&self) -> GameZones {
        self.known().game
    }

    /// Refuses the opening of `level` as `zone` where it is there, or kept over another level.
    pub(crate) fn check(&self, zone: ZoneId, level: AssetUUID) -> Result<(), ZoneRefused> {
        self.state.lock_recovered().zones.check(zone, level)
    }

    /// Notes that `zone` of `world` is being opened from `level` by the load of ticket `ticket`.
    pub(crate) fn begin(
        &self,
        world: &mut World,
        zone: ZoneId,
        level: AssetUUID,
        ticket: LoadTicket,
    ) {
        let opening = Opening {
            ticket,
            level,
            directory: world.directory(),
            file: None,
            sheet: None,
            brought: Vec::new(),
            without: Vec::new(),
        };
        let mut state = self.state.lock_recovered();
        state.zones.opening.insert(zone, opening);
    }

    /// Forgets the opening, or the game, of ticket `ticket`, landed or withdrawn, if it is one.
    pub(crate) fn end(&self, ticket: LoadTicket) {
        let mut state = self.state.lock_recovered();
        let ended = state
            .zones
            .opening
            .extract_if(.., |_, o| o.ticket == ticket);
        let ended: Vec<_> = ended.collect();
        let game = state.games.remove(&ticket);
        drop(state);
        drop((ended, game));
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

    /// Returns what `zone` is to be opened with; call it off the frame.
    pub(crate) fn kept(&self, zone: ZoneId) -> Kept {
        let mut state = self.state.lock_recovered();
        let game = state.zones.game.clone();
        let mut directory = EntityDirectory::default();
        if let Some(opening) = state.zones.opening.get_mut(&zone) {
            directory = opening.directory.clone();
            opening.without.clone_from(&game.without);
        }
        drop(state);
        let sheet = game.closed.get(&zone).cloned();
        // A zone opened first has no one from elsewhere.
        let away = sheet.as_ref().map(|_| game.who_is_away());
        let away = away.unwrap_or_default();
        let directory = match &sheet {
            Some(_) => game.tell(directory, &away),
            None => directory,
        };
        Kept {
            sheet,
            directory,
            met: game.met,
            away,
            without: game.without,
        }
    }

    /// Notes the file of the level that the opening of ticket `ticket` read, the sheet it was
    /// prepared over, and those it brings that are away from their level.
    pub(crate) fn note_read(
        &self,
        ticket: LoadTicket,
        file: Arc<SceneFile>,
        sheet: Option<Arc<ZoneSheet>>,
        brought: Vec<Arc<Away>>,
    ) {
        let mut state = self.state.lock_recovered();
        let mut openings = state.zones.opening.values_mut();
        let former = openings
            .find(|opening| opening.ticket == ticket)
            .map(|opening| {
                let sheet = std::mem::replace(&mut opening.sheet, sheet);
                let brought = std::mem::replace(&mut opening.brought, brought);
                (opening.file.replace(file), sheet, brought)
            });
        drop(state);
        drop(former);
    }

    /// Returns whether `prepared` opens `zone` in `world` as it is to open now: over the sheet
    /// it has, without the travellers met, naming whom it did.
    ///
    /// One that does not is to be prepared again: it is told who is in `world` now. One that does
    /// is about to land, and is told no more.
    pub(crate) fn suits(&self, world: &mut World, zone: ZoneId, prepared: &Prepared) -> bool {
        let state = self.state.lock_recovered();
        let zones = &state.zones;
        let is_over = zones.is_over_its_sheet(zone) && zones.is_without_the_same(zone);
        let suits = is_over && prepared.opens(zone, &state.zones.game.met);
        drop(state);
        let suits = suits && prepared.binds_as_now(world);
        let directory = if suits {
            EntityDirectory::default()
        } else {
            world.directory()
        };
        let mut state = self.state.lock_recovered();
        let opening = state.zones.opening.get_mut(&zone);
        let former = opening.map(|opening| std::mem::replace(&mut opening.directory, directory));
        drop(state);
        drop(former);
        suits
    }

    /// Returns whether the opening of `zone`, refused, was prepared for what the game goes
    /// without now.
    ///
    /// One that was not is to be prepared again: what it lacked may be accepted since.
    pub(crate) fn is_refused_for_good(&self, zone: ZoneId) -> bool {
        self.state.lock_recovered().zones.is_without_the_same(zone)
    }

    /// Notes that the game goes without `missing` too.
    pub(crate) fn go_without(&self, missing: &[AssetUUID]) {
        let mut state = self.state.lock_recovered();
        let without = &mut state.zones.game.without;
        without.extend(missing);
        without.sort_unstable();
        without.dedup();
    }

    /// Notes the travellers of `world`: none of them is brought by a level again.
    pub(crate) fn meet(&self, world: &World) {
        let travellers = world.travellers();
        let mut state = self.state.lock_recovered();
        let travellers = travellers.into_iter().map(|(_, known)| known);
        state.zones.game.met.extend(travellers);
    }

    /// Notes that `zone`, just landed in `world`, is open; it becomes the active one if it is
    /// alone and the game has none.
    pub(crate) fn open(&self, world: &mut World, zone: ZoneId) {
        self.meet(world);
        let mut state = self.state.lock_recovered();
        let State { zones, tidying, .. } = &mut *state;
        let opened = zones.opening.remove(&zone);
        let brought = opened.as_ref().map_or(&[][..], |opened| &opened.brought);
        let sheet = zones.game.note_landed(zone, brought);
        let open = &mut zones.game.open;
        let is_alone = open.is_empty();
        // What it brought may name whom nothing did as the search began.
        let sweep = tidying.sweep.take();
        // One a load read nothing for was put back whole: it notes its file itself.
        if let Some(Opening {
            level,
            file: Some(file),
            ..
        }) = &opened
        {
            let (level, file) = (*level, Arc::clone(file));
            open.push(OpenZone { zone, level, file });
        }
        drop(state);
        drop((opened, sheet, sweep));
        if is_alone && world.active_zone().is_none() {
            world.set_active_zone(Some(zone));
        }
    }

    /// Puts `zone` back in `world` as it was left, when it is held whole and still fits it.
    ///
    /// One that does not is let go of: its sheet has what was done in it, and its entities
    /// sleep on for it.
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
        let is_back = whole.revision == revisions.generation() && {
            let refused = world.put_zone_in(zone_out);
            refused.is_ok()
        };
        if !is_back {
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
        let open = &mut state.zones.game.open;
        let place = open.iter().position(|open| open.zone == zone)?;
        let OpenZone { level, file, .. } = open.remove(place);
        let oldest = open.first().map(|open| open.zone);
        drop(state);

        world.let_travellers_off(zone);
        self.meet(world);
        if world.active_zone() == Some(zone) {
            world.set_active_zone(oldest);
        }
        let game = self.state.lock_recovered().zones.game.clone();
        let away = Away::but_home(&game.away, world, zone);
        let back = Away::back_home(&game.away, world, zone);
        let left = world.take_zone_out(zone);
        let entities = left.len();
        let stamps = Arc::new(FrozenStamps::of(revisions, stamps));
        let directory = world.directory().also_knowing(game.drawn());
        let sheet = ZoneSheet::of(&left, level, Arc::clone(&file), stamps, directory);
        let sheet = Arc::new(sheet.with_back(back));
        let whole = Whole {
            zone: left,
            sheet: Arc::clone(&sheet),
            file,
            revision: revisions.generation(),
        };
        let mut state = self.state.lock_recovered();
        let former = std::mem::replace(&mut state.zones.game.away, away);
        state.zones.game.closed.insert(zone, Arc::clone(&sheet));
        state.whole.insert(zone, whole);
        drop(state);
        drop((former, game));
        Some(ZoneSheetRequest {
            zone,
            entities,
            sheet,
        })
    }

    /// Lets go of the zones held whole whose sheet is written, but those being opened again.
    ///
    /// Their entities sleep on: the sheet brings them back under their ids.
    pub(crate) fn release_written(&self) {
        let mut state = self.state.lock_recovered();
        let State { zones, whole, .. } = &mut *state;
        let is_done = |zone: &ZoneId, whole: &mut Whole| {
            whole.sheet.is_written() && !zones.opening.contains_key(zone)
        };
        let done: Vec<_> = whole.extract_if(is_done).collect();
        drop(state);
        drop(done);
    }

    /// Gives `world` back the ids asleep that the search under way found no one names, and files
    /// another on `sweeps` once many sleep.
    ///
    /// None is begun while a load is in flight, as `is_loading` says, nor before every sheet is
    /// written: what they hold may name someone.
    pub(crate) fn tidy(&self, world: &mut World, is_loading: bool, sweeps: &Channel<SleepSweep>) {
        let mut state = self.state.lock_recovered();
        let done = state.tidying.sweep.take_if(|sweep| sweep.is_done());
        drop(state);
        if let Some(sweep) = done {
            sweep.give_back(world);
            self.state.lock_recovered().tidying = Tidying::done(world);
        }
        let state = self.state.lock_recovered();
        if is_loading || !state.tidying.is_due(world) {
            return;
        }
        let sheets: Vec<_> = state.zones.game.closed.values().cloned().collect();
        drop(state);
        if sheets.iter().all(|sheet| sheet.is_written()) {
            let sweep = SleepSweep::of(world, sheets);
            sweeps.send(sweep.clone());
            self.state.lock_recovered().tidying.sweep = Some(sweep);
        }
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
            number: state.last_game + 1,
            ..Zones::default()
        };
        state.last_game = forgotten.number;
        let zones = std::mem::replace(&mut state.zones, forgotten);
        let whole = std::mem::take(&mut state.whole);
        let tidying = std::mem::take(&mut state.tidying);
        drop(state);
        drop((zones, whole, tidying));
        world.set_active_zone(None);
        world.forget_sleepers();
    }

    /// Notes the zones of the game that the load of ticket `ticket` read.
    pub(crate) fn note_game(&self, ticket: LoadTicket, zones: GameZones) {
        let mut state = self.state.lock_recovered();
        let former = state.games.insert(ticket, zones);
        drop(state);
        drop(former);
    }

    /// Takes the zones of the game that the load of ticket `ticket` read, if it read one.
    pub(crate) fn take_game(&self, ticket: LoadTicket) -> Option<GameZones> {
        self.state.lock_recovered().games.remove(&ticket)
    }

    /// Has the zones and the sections be those of `game`, just landed in the place of one
    /// forgotten.
    ///
    /// An opening filed since stays, but of a zone it has open, or kept over another level.
    pub(crate) fn go_on_with(&self, mut game: GameZones) {
        self.sections.put(&std::mem::take(&mut game.sections));
        let mut state = self.state.lock_recovered();
        let openings = std::mem::take(&mut state.zones.opening);
        state.zones.game = game;
        state.zones.go_on(openings);
    }

    /// Puts the zones and the sections back as `then` has them; the world goes back too, who
    /// sleeps with it.
    ///
    /// `is_pending` says which loads are in flight: an opening filed since, not landed, stays,
    /// but of a zone that is there then, or was kept over another level. What the player
    /// accepted since that the same game goes without, it goes without still.
    pub(crate) fn go_back(&self, mut then: Zones, is_pending: impl Fn(LoadTicket) -> bool) {
        self.sections.put(&std::mem::take(&mut then.game.sections));
        then.opening.retain(|_, opening| is_pending(opening.ticket));
        let mut state = self.state.lock_recovered();
        let State {
            zones,
            whole,
            tidying,
            ..
        } = &mut *state;
        if then.number == zones.number {
            then.game.without.clone_from(&zones.game.without);
        }
        let since = std::mem::take(&mut zones.opening).into_iter();
        then.go_on(since.filter(|(_, opening)| is_pending(opening.ticket)));
        let undone = std::mem::replace(zones, then);
        let is_left_since = |zone: &ZoneId, whole: &mut Whole| {
            let kept = zones.game.closed.get(zone);
            !kept.is_some_and(|kept| Arc::ptr_eq(kept, &whole.sheet))
        };
        let since: Vec<_> = whole.extract_if(is_left_since).collect();
        let tidying = std::mem::take(tidying);
        drop(state);
        drop((undone, since, tidying));
    }
}

/// What a zone is opened with.
pub(crate) struct Kept {
    /// What it kept when it was left, if it was.
    pub(crate) sheet: Option<Arc<ZoneSheet>>,
    /// The travellers met.
    pub(crate) met: BTreeSet<PersistentId>,
    /// Who the entities of the game are.
    pub(crate) directory: EntityDirectory,
    /// Those of the game away from their level, if its sheet may draw some.
    pub(crate) away: Vec<Arc<Away>>,
    /// The stamps the game goes without.
    pub(crate) without: Vec<AssetUUID>,
}

/// What the lock holds.
#[derive(Default)]
struct State {
    zones: Zones,
    /// The number of the game begun last.
    last_game: u64,
    /// The zones left whose sheet is not written yet, or that are being opened again.
    whole: HashMap<ZoneId, Whole>,
    /// Those of the games read and not landed, by the ticket of the load.
    games: HashMap<LoadTicket, GameZones>,
    tidying: Tidying,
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

#[cfg(test)]
mod tests;
