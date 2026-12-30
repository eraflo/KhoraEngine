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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{EntityReserver, ReservationHold, ZoneId};
use khora_core::event::{Channel, WhenFull};
use khora_core::lane::Lease;
use khora_core::scene::SceneFile;
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::ecs::World;
use khora_data::scene::loading::{
    LoadKind, LoadTicket, PreparedLoad, Refile, SceneFetch, SceneLoadRequest, SceneLoading,
    SceneSource,
};
use khora_data::scene::record::{LoadReport, ReportEntry};
use khora_data::scene::{
    prepare_with, prepare_zone_with, FollowRequest, LoadCatalog, LoadFailure, Prepared,
    SceneRecord, SleepSweep, StampRevisions, StampSource, ZoneOpening, ZoneSheetRequest,
};

use crate::levels::LevelSource;
use crate::serialization::{SerializationService, SerializationServiceError};
use crate::systems::scene_intake::land_in_turn;
use crate::zones::{Kept, ZoneHub, ZoneRefused};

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
        if !tickets.taken.remove(&ticket) {
            tickets.landed.insert(ticket, outcome);
        }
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

    /// Reads and prepares what `request` loads against `catalog`, its ids held by `hold`.
    fn prepare(
        &self,
        request: &SceneLoadRequest,
        catalog: &LoadCatalog,
        hold: ReservationHold,
    ) -> Result<(Prepared, Vec<ReportEntry>), SerializationServiceError> {
        let stamps = &*request.stamps;
        match &request.kind {
            LoadKind::Add(source) | LoadKind::Replace(source) => {
                let file = Arc::new(read(source)?);
                SerializationService::prepare_file_with(file, catalog, hold, stamps)
            }
            LoadKind::Game { save, level, base } => {
                let (save, base) = (read(save)?, read(base)?);
                SerializationService::prepare_game_with(&save, *level, &base, catalog, hold, stamps)
            }
            LoadKind::Zone { zone, .. } if self.zones.is_whole(*zone) => {
                // Put back as it was left: nothing is read, nothing is brought.
                let nothing = prepare_with(catalog, hold, SceneRecord::default());
                let nothing = nothing.map_err(SerializationServiceError::LoadFailed)?;
                Ok((nothing, Vec::new()))
            }
            LoadKind::Zone { zone, source, .. } => {
                let file = Arc::new(read(source)?);
                let Kept {
                    sheet,
                    met,
                    directory,
                } = self.zones.kept(*zone);
                let opening = ZoneOpening {
                    zone: *zone,
                    file: &file,
                    sheet: sheet.as_deref(),
                    had: &met,
                    directory: &directory,
                };
                let prepared = prepare_zone_with(catalog, hold, opening, stamps);
                let prepared = prepared.map_err(SerializationServiceError::LoadFailed)?;
                self.zones.note_read(request.ticket, file, sheet);
                Ok(prepared)
            }
        }
    }
}

impl SceneLoading for SceneLoadHub {
    fn prepare_leased(&self, mut request: SceneLoadRequest) -> (PreparedLoad, Option<Lease>) {
        let again = request.clone();
        let ticket = request.ticket;
        let replaces = matches!(request.kind, LoadKind::Replace(_) | LoadKind::Game { .. });
        let refile = Some(Refile {
            requests: self.requests.clone(),
            request: again,
        });
        // Withdrawn already: nothing is read for it, its stamps are of no use.
        if self.tickets.lock_recovered().cancelled.contains(&ticket) {
            let prepared = PreparedLoad {
                ticket,
                replaces,
                outcome: Err("the load was withdrawn".to_owned()),
                refile: None,
            };
            return (prepared, None);
        }
        let Some(target) = self.target() else {
            let prepared = PreparedLoad {
                ticket,
                replaces,
                outcome: Err("no world was published to load into".to_owned()),
                refile,
            };
            return (prepared, None);
        };
        let hold = request
            .hold
            .take()
            .unwrap_or_else(|| target.reserver.hold());
        let read_at = self.revisions.generation();
        // A fetch or a decoder that panics fails this load alone: its outcome
        // is filed, so the loads filed after it are not held back for it.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (load, left_out) = self.prepare(&request, &target.catalog, hold)?;
            // Turned down at the boundary, it is prepared again from its request.
            Ok((load.without_source(), left_out))
        }))
        .unwrap_or_else(|panic| {
            let why = panic
                .downcast_ref::<&str>()
                .map(|why| (*why).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_owned());
            Err(SerializationServiceError::LoadFailed(failed(format!(
                "preparing the load panicked: {why}"
            ))))
        })
        .map_err(|error| error.to_string());
        if let Err(message) = &outcome {
            log::warn!("scene load {}: {message}", ticket.0);
        }
        {
            let mut tickets = self.tickets.lock_recovered();
            if tickets.pending.contains(&ticket) {
                tickets.read_at.insert(ticket, read_at);
            }
        }
        // A change of the world's components, or of the stamps its imprints
        // stand on, before the boundary turns it down: it is prepared again.
        let prepared_against = target.catalog.generation();
        let generation = Arc::clone(&target.generation);
        let revisions = Arc::clone(&self.revisions);
        let lease = Lease::new(move || {
            generation.load(Ordering::Acquire) == prepared_against
                && revisions.generation() == read_at
        });
        let prepared = PreparedLoad {
            ticket,
            replaces,
            outcome,
            refile,
        };
        (prepared, Some(lease))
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

/// Returns the scene file `source` holds, its bytes fetched when not at hand.
fn read(source: &SceneSource) -> Result<SceneFile, SerializationServiceError> {
    let fetched;
    let bytes: &[u8] = match source {
        SceneSource::Bytes(bytes) => bytes,
        SceneSource::Fetch(fetch) => {
            fetched = fetch.fetch().map_err(|error| {
                SerializationServiceError::LoadFailed(failed(format!(
                    "the scene file could not be read: {error}"
                )))
            })?;
            &fetched
        }
    };
    SceneFile::from_bytes(bytes).map_err(|error| {
        SerializationServiceError::LoadFailed(failed(format!(
            "the bytes hold no scene file: {error:?}"
        )))
    })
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
