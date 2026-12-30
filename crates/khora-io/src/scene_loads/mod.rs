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

//! Scene loads filed by a host with a [`LoadTicket`], prepared off the frame
//! and committed at a frame's boundary, in the order filed.
//!
//! The `loading` family prepares a load; the `scene_intake` `DataSystem` commits
//! it and files its outcome under the ticket, for `take_outcome`.
//!
//! See the book: concepts/serialization.md, "Atomic loading".

mod preparing;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{EntityReserver, ZoneId};
use khora_core::event::{Channel, WhenFull};
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::ecs::World;
use khora_data::scene::loading::{
    LoadKind, LoadTicket, PreparedLoad, SceneFetch, SceneLoadRequest, SceneLoading, SceneSource,
};
use khora_data::scene::record::{LoadReport, ReportEntry};
use khora_data::scene::{
    FollowRequest, GameToOpen, GameToSave, GameZones, LoadCatalog, LoadFailure, Prepared,
    SleepSweep, StampRevisions, StampSource, ZoneSheetRequest,
};

use crate::levels::LevelSource;
use crate::serialization::{SerializationService, SerializationServiceError};
use crate::systems::scene_intake::land_in_turn;
use crate::zones::{ZoneHub, ZoneRefused};

/// What a scene load filed off the frame came to: what it adapted, or why
/// it changed nothing.
pub type LoadOutcome = Result<LoadReport, SerializationServiceError>;

/// How many loads may wait to be prepared: past it, a load filed fails at once.
const LOAD_BACKLOG: usize = 64;

/// The world loads are prepared against, as it was at its last boundary.
struct Target {
    catalog: Arc<LoadCatalog>,
    reserver: Arc<EntityReserver>,
    /// The world's catalogue generation, as it moves.
    generation: Arc<AtomicU64>,
}

/// The tickets filed and not landed, the loads prepared and waiting for the
/// loads filed before them, and the outcomes landed and not taken.
#[derive(Default)]
struct Tickets {
    /// In the order filed: a load lands only once every load filed before
    /// it has.
    pending: BTreeSet<LoadTicket>,
    waiting: BTreeMap<LoadTicket, PreparedLoad>,
    /// Withdrawn while in flight: prepared, they land nothing.
    cancelled: HashSet<LoadTicket>,
    landed: HashMap<LoadTicket, LoadOutcome>,
    /// The revisions' generation each load in flight read its stamps at.
    read_at: HashMap<LoadTicket, u64>,
    /// Why each load in flight that cannot land could not be prepared.
    refused: HashMap<LoadTicket, SerializationServiceError>,
    /// Those in flight again whose outcome was taken when they first landed: they give no other.
    taken: HashSet<LoadTicket>,
}

/// The scene loads in flight: the requests filed, what they are prepared
/// against, and the outcomes landed, by ticket.
///
/// Its locks are leaves: held only to file, look up or take, never across a
/// call out.
pub struct SceneLoadHub {
    requests: Channel<SceneLoadRequest>,
    next: AtomicU64,
    target: Mutex<Option<Arc<Target>>>,
    // Whole after every write: read through the poison.
    tickets: Mutex<Tickets>,
    /// The stamps the world's imprints were laid from.
    revisions: Arc<StampRevisions>,
    /// The zones the game opened.
    zones: Arc<ZoneHub>,
    /// The sheets of the zones left, to be written off the frame.
    sheets: Channel<ZoneSheetRequest>,
    /// The search for the ids of the zones left that no one names, to be run off the frame.
    sweeps: Channel<SleepSweep>,
}

impl SceneLoadHub {
    /// Returns a hub with nothing filed, whose loads lay imprints from `revisions`.
    ///
    /// For a world no engine runs: a runtime's is installed by [`install_scene_loading`].
    pub fn new(revisions: Arc<StampRevisions>) -> Self {
        Self {
            requests: Channel::bounded(LOAD_BACKLOG, WhenFull::Reject),
            next: AtomicU64::new(1),
            target: Mutex::new(None),
            tickets: Mutex::new(Tickets::default()),
            revisions,
            zones: Arc::default(),
            sheets: Channel::bounded(LOAD_BACKLOG, WhenFull::Reject),
            // One is under way at most: another in the channel was given up.
            sweeps: Channel::bounded(1, WhenFull::DropOldest),
        }
    }

    /// Returns the zones the game opened.
    pub fn zones(&self) -> &Arc<ZoneHub> {
        &self.zones
    }

    /// Files the opening of `level`, read from `levels`, as `zone`, over what it kept if it was left.
    ///
    /// It lands at a frame's boundary, in its turn among the loads filed. The stamps it
    /// links to are read from `stamps`.
    ///
    /// # Errors
    ///
    /// [`ZoneRefused::AlreadyOpen`] for a zone open or being opened, and
    /// [`ZoneRefused::OtherLevel`] for one left that was opened from another level.
    pub fn open_zone(
        &self,
        world: &mut World,
        zone: ZoneId,
        level: AssetUUID,
        levels: Arc<dyn LevelSource>,
        stamps: Arc<dyn StampSource + Send + Sync>,
    ) -> Result<LoadTicket, ZoneRefused> {
        self.zones.check(zone, level)?;
        self.zones.meet(world);
        let ticket = self.new_ticket();
        self.zones.begin(world, zone, level, ticket);
        let source = SceneSource::Fetch(Arc::new(LevelFetch { levels, level }));
        let kind = LoadKind::Zone {
            zone,
            level,
            source,
        };
        self.file_as(ticket, world, kind, stamps);
        Ok(ticket)
    }

    /// Closes `zone`, keeping what was done in it, or withdraws its opening.
    ///
    /// The travellers in it stay, as the game's. Returns `false` for a zone neither open nor
    /// being opened.
    pub fn close_zone(
        &self,
        world: &mut World,
        zone: ZoneId,
        stamps: Arc<dyn StampSource + Send + Sync>,
    ) -> bool {
        if let Some(ticket) = self.zones.opening(zone) {
            self.cancel(ticket);
            return true;
        }
        let Some(sheet) = self.zones.close(world, zone, &self.revisions, stamps) else {
            return false;
        };
        let dropped = self.sheets.dropped();
        self.sheets.send(sheet.clone());
        if self.sheets.dropped() != dropped {
            // Given back past the channel's bound: a zone left is always written.
            self.sheets.restore(vec![sheet]);
        }
        true
    }

    /// Replaces what `world` holds with the game `save` holds and its zones, at the call.
    ///
    /// `level` is the level of the game itself and its scene file, `None` for a game all in
    /// zones; the levels of the zones it had open are read from `levels`. What is filed
    /// already lands after.
    ///
    /// # Errors
    ///
    /// Why it cannot be loaded; the world and the zones known are then as they were.
    pub fn load_game(
        &self,
        world: &mut World,
        save: &SceneFile,
        level: Option<(AssetUUID, &SceneFile)>,
        levels: &dyn LevelSource,
        stamps: &dyn StampSource,
    ) -> LoadOutcome {
        let game = GameToOpen {
            save,
            level,
            levels,
        };
        let (catalog, hold) = (world.load_catalog(), world.hold_freed());
        let prepared = SerializationService::prepare_save(game, &catalog, hold, stamps);
        let (prepared, left_out, zones) = prepared?;
        let mut report = self.replace(world, prepared, Some(zones));
        report.entries.extend(left_out);
        Ok(report)
    }

    /// Saves the game `world` runs over `level`, and every zone it opened, at the call.
    ///
    /// `level` is the level of the game itself and its scene file, `None` for a game all in
    /// zones. Returns what the save left out too.
    ///
    /// # Errors
    ///
    /// When the level cannot be read or expanded, or the game or a zone, which is then named,
    /// cannot be written.
    pub fn save_game(
        &self,
        world: &mut World,
        level: Option<(AssetUUID, &SceneFile)>,
        goal: SerializationGoal,
        stamps: &dyn StampSource,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SerializationServiceError> {
        let (photo, zones) = (world.photo(), self.zones.game());
        let game = GameToSave {
            world: &photo,
            level,
            zones: &zones,
        };
        SerializationService::write_game(game, goal, stamps)
    }

    /// Lands `prepared` in the place of what `world` holds, with `game`, the zones it has.
    pub(crate) fn replace(
        &self,
        world: &mut World,
        prepared: Prepared,
        game: Option<GameZones>,
    ) -> LoadReport {
        self.zones.forget_all(world);
        let restore = |stamps| self.revisions.restore(stamps);
        let report = SerializationService::replace_with(prepared, world, restore);
        if let Some(game) = game {
            self.zones.go_on_with(game);
        }
        report
    }

    /// Prepares and lands everything filed, at the call, in a world no engine runs.
    pub fn land_here(&self, world: &mut World) {
        self.publish(world);
        // A load prepared again is filed again: until none is.
        while !self.requests.is_empty() {
            let filed = self.requests.drain().into_iter();
            let prepared = filed.map(|request| self.prepare_leased(request).0);
            land_in_turn(prepared.collect(), None, world, None, self);
        }
        for request in self.sheets.drain() {
            // One that cannot be written says so itself.
            let _ = request.sheet.write();
        }
        self.zones.release_written();
        self.tidy_zones(world);
        for sweep in self.sweeps.drain() {
            sweep.run();
        }
        self.tidy_zones(world);
    }

    /// Gives `world` back the ids of the zones left that no one names, once they are many.
    pub(crate) fn tidy_zones(&self, world: &mut World) {
        let is_loading = !self.tickets.lock_recovered().pending.is_empty();
        self.zones.tidy(world, is_loading, &self.sweeps);
    }

    /// Files `kind` to be loaded into `world`, and returns the ticket its outcome lands under.
    ///
    /// Prepared off the frame against `world`'s catalogue as it is now, its ids
    /// held from the slots `world` freed; the stamps it links to are read from
    /// `stamps`. A load the backlog refuses lands an error at once.
    pub fn file(
        &self,
        world: &mut World,
        kind: LoadKind,
        stamps: Arc<dyn StampSource + Send + Sync>,
    ) -> LoadTicket {
        let ticket = self.new_ticket();
        self.file_as(ticket, world, kind, stamps);
        ticket
    }

    fn new_ticket(&self) -> LoadTicket {
        LoadTicket(self.next.fetch_add(1, Ordering::Relaxed))
    }

    /// Files `kind` under `ticket`, as [`file`](Self::file) does.
    fn file_as(
        &self,
        ticket: LoadTicket,
        world: &mut World,
        kind: LoadKind,
        stamps: Arc<dyn StampSource + Send + Sync>,
    ) {
        self.publish(world);
        self.tickets.lock_recovered().pending.insert(ticket);
        let dropped = self.requests.dropped();
        self.requests.send(SceneLoadRequest {
            ticket,
            kind,
            stamps,
            hold: Some(world.hold_freed()),
        });
        // Refused by a full backlog: the request, and its hold, are gone.
        if self.requests.dropped() != dropped {
            let message = format!("{LOAD_BACKLOG} scene loads are already waiting");
            log::warn!("scene load {}: refused, {message}", ticket.0);
            self.land(
                ticket,
                Err(SerializationServiceError::LoadFailed(failed(message))),
            );
        }
    }

    /// Files `outcome`, of a load done at the call, and returns the ticket it is taken by.
    pub fn file_done(&self, outcome: LoadOutcome) -> LoadTicket {
        let ticket = self.new_ticket();
        self.tickets.lock_recovered().landed.insert(ticket, outcome);
        ticket
    }

    /// Takes the outcome of the load filed as `ticket`, once it landed:
    /// `None` while it is in flight, and once taken.
    pub fn take_outcome(&self, ticket: LoadTicket) -> Option<LoadOutcome> {
        self.tickets.lock_recovered().landed.remove(&ticket)
    }

    /// Returns whether the load filed as `ticket` is still in flight.
    pub fn is_pending(&self, ticket: LoadTicket) -> bool {
        self.tickets.lock_recovered().pending.contains(&ticket)
    }

    /// Withdraws the load filed as `ticket`, while in flight: it lands nothing, files no outcome.
    pub fn cancel(&self, ticket: LoadTicket) {
        let withdrawn = {
            let mut tickets = self.tickets.lock_recovered();
            if !tickets.pending.remove(&ticket) {
                return;
            }
            tickets.read_at.remove(&ticket);
            tickets.refused.remove(&ticket);
            tickets.taken.remove(&ticket);
            let waiting = tickets.waiting.remove(&ticket);
            if waiting.is_none() {
                tickets.cancelled.insert(ticket);
            }
            waiting
        };
        self.zones.end(ticket);
        // Dropped past the lock: its hold gives its ids back.
        drop(withdrawn);
    }

    /// Returns the loads in flight.
    pub(crate) fn in_flight(&self) -> BTreeSet<LoadTicket> {
        self.tickets.lock_recovered().pending.clone()
    }

    /// Returns the ticket the next load filed takes.
    pub(crate) fn next_ticket(&self) -> LoadTicket {
        LoadTicket(self.next.load(Ordering::Relaxed))
    }

    /// Returns whether a load filed before the one of ticket `until` is still in flight.
    pub(crate) fn is_waiting_before(&self, until: LoadTicket) -> bool {
        let tickets = self.tickets.lock_recovered();
        tickets.pending.first().is_some_and(|first| *first < until)
    }

    /// Files `request`, which landed, once more under its ticket: the world went back to
    /// when it was in flight.
    ///
    /// Past the backlog's bound, as any request filed again.
    pub(crate) fn file_again(&self, request: SceneLoadRequest) {
        let undone;
        {
            let mut tickets = self.tickets.lock_recovered();
            tickets.pending.insert(request.ticket);
            // The outcome of a landing undone is nobody's.
            undone = tickets.landed.remove(&request.ticket);
            if undone.is_none() {
                tickets.taken.insert(request.ticket);
            }
        }
        drop(undone);
        self.requests.restore(vec![request]);
    }

    /// Takes the loads `prepared` in, and returns those whose turn came, in the order filed.
    ///
    /// A load's turn comes once every load filed before it landed or was
    /// withdrawn, and never for one filed from the ticket `until` on. A withdrawn load is dropped.
    pub(crate) fn in_turn(
        &self,
        prepared: Vec<PreparedLoad>,
        until: Option<LoadTicket>,
    ) -> Vec<PreparedLoad> {
        let mut withdrawn = Vec::new();
        let mut turn = Vec::new();
        {
            let mut tickets = self.tickets.lock_recovered();
            for load in prepared {
                if tickets.cancelled.remove(&load.ticket) {
                    withdrawn.push(load);
                } else {
                    tickets.waiting.insert(load.ticket, load);
                }
            }
            let Tickets {
                pending, waiting, ..
            } = &mut *tickets;
            let due = |ticket: &&LoadTicket| until.is_none_or(|until| **ticket < until);
            for ticket in pending.iter().take_while(due) {
                match waiting.remove(ticket) {
                    Some(load) => turn.push(load),
                    None => break,
                }
            }
        }
        drop(withdrawn);
        turn
    }

    /// Puts back the loads of a turn not landed, after one filed again stopped it.
    pub(crate) fn wait_again(&self, loads: impl IntoIterator<Item = PreparedLoad>) {
        let mut tickets = self.tickets.lock_recovered();
        for load in loads {
            tickets.waiting.insert(load.ticket, load);
        }
    }

    /// Publishes `world` as the world loads are prepared against.
    ///
    /// Nothing is done when it is the same world, its components unchanged.
    pub(crate) fn publish(&self, world: &World) {
        let reserver = world.reserver();
        let generation = world.components().generation();
        let mut target = self.target.lock_recovered();
        if target.as_ref().is_some_and(|target| {
            target.catalog.generation() == generation && Arc::ptr_eq(&target.reserver, &reserver)
        }) {
            return;
        }
        *target = Some(Arc::new(Target {
            catalog: world.load_catalog(),
            reserver,
            generation: world.catalog_generation(),
        }));
    }

    /// Files `outcome` under `ticket`: the load landed.
    ///
    /// Landed once already, it gives this one only if nobody took the first.
    pub(crate) fn land(&self, ticket: LoadTicket, outcome: LoadOutcome) {
        self.zones.end(ticket);
        let mut tickets = self.tickets.lock_recovered();
        tickets.pending.remove(&ticket);
        tickets.read_at.remove(&ticket);
        tickets.refused.remove(&ticket);
        if !tickets.taken.remove(&ticket) {
            tickets.landed.insert(ticket, outcome);
        }
    }

    /// Takes why the load `ticket` could not be prepared, when this hub prepared it.
    pub(crate) fn take_refusal(&self, ticket: LoadTicket) -> Option<SerializationServiceError> {
        self.tickets.lock_recovered().refused.remove(&ticket)
    }

    /// Returns whether the load `ticket` read a stamp's revision that gave way since.
    ///
    /// Landed, its imprints would stand on another revision than the world's.
    pub(crate) fn is_outdated(&self, ticket: LoadTicket) -> bool {
        let read_at = self.tickets.lock_recovered().read_at.get(&ticket).copied();
        read_at.is_some_and(|read_at| read_at != self.revisions.generation())
    }

    /// Returns the stamps the world's imprints were laid from.
    pub fn revisions(&self) -> &Arc<StampRevisions> {
        &self.revisions
    }

    fn target(&self) -> Option<Arc<Target>> {
        self.target.lock_recovered().clone()
    }
}

/// A level's scene file, read off the frame.
struct LevelFetch {
    levels: Arc<dyn LevelSource>,
    level: AssetUUID,
}

impl SceneFetch for LevelFetch {
    fn fetch(&self) -> Result<Vec<u8>, String> {
        self.levels.level(self.level)
    }
}

/// Returns a load that failed before it adapted anything.
fn failed(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: LoadReport::default(),
    }
}

/// Installs in `runtime` a [`SceneLoadHub`], its request channel and its [`SceneLoading`].
///
/// The hub is held as `Arc<SceneLoadHub>` for the hosts that file loads. With it come
/// the [`StampRevisions`] its loads lay imprints from, a host's own when it installed one,
/// and the channels their follows, the sheets of the zones left and the searches of their ids
/// are filed on. Replaces nothing installed.
pub fn install_scene_loading(runtime: &mut Runtime) {
    if runtime.resources.get::<Arc<SceneLoadHub>>().is_some() {
        return;
    }
    let revisions = revisions_of(runtime);
    // One follow is under way at most.
    let follows = Channel::<FollowRequest>::bounded(1, WhenFull::Reject);
    runtime.resources.insert(follows);
    let hub = Arc::new(SceneLoadHub::new(revisions));
    runtime.resources.insert(hub.sheets.clone());
    runtime.resources.insert(hub.sweeps.clone());
    runtime.resources.insert(hub.requests.clone());
    let loading: Arc<dyn SceneLoading> = Arc::clone(&hub) as Arc<dyn SceneLoading>;
    runtime.resources.insert(loading);
    runtime.resources.insert(hub);
}

/// Returns the stamps `runtime`'s world's imprints are laid from, installed when they are not.
pub(crate) fn revisions_of(runtime: &mut Runtime) -> Arc<StampRevisions> {
    if let Some(own) = runtime.resources.get::<Arc<StampRevisions>>() {
        return Arc::clone(own);
    }
    let revisions = Arc::new(StampRevisions::new());
    runtime.resources.insert(Arc::clone(&revisions));
    revisions
}
