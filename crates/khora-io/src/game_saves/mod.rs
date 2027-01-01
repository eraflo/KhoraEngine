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

//! Game saves filed by a host with a [`SaveTicket`], written off the frame.
//!
//! See the book: concepts/saves.md, "Saving while the game runs".

mod on_disk;

use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::event::{Channel, Supersedes, WhenFull};
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::ecs::World;
use khora_data::scene::record::ReportEntry;
use khora_data::scene::saving::{GameSave, GameSaveRequest, GameSaving, SaveTicket};
use khora_data::scene::{FrozenStamps, GameToSave, LevelSource, StampRevisions, StampSource};

use crate::scene_loads::{revisions_of, SceneLoadHub};
use crate::serialization::{SerializationService, SerializationServiceError};
use crate::zones::ZoneHub;

pub use on_disk::{read_save, write_save, SaveUnreadable};

/// What a game save filed off the frame came to: how it ended, or why the former file stands.
pub type GameSaveOutcome = Result<SaveEnd, SerializationServiceError>;

/// How many files may wait to be written: past it, a save filed fails at once.
///
/// Each keeps a photo of the world, so what the world writes meanwhile is held twice.
const SAVE_BACKLOG: usize = 8;

/// How many outcomes nobody took are kept, the oldest forgotten first.
const OUTCOMES_KEPT: usize = 64;

/// How a filed save ended.
#[derive(Debug, Clone, PartialEq)]
pub enum SaveEnd {
    /// The file is written; what the save left out.
    Written(Vec<ReportEntry>),
    /// A newer save of the same file took its place before it was written.
    Replaced,
}

/// The game saves in flight, and the outcomes not taken, by ticket.
///
/// Its locks descend in one order: the save being written, the tickets, the channel's own.
pub struct GameSaveHub {
    requests: Channel<GameSaveRequest>,
    next: AtomicU64,
    /// Held by whoever writes a save: one at a time, so a file never goes back in time.
    writing: Mutex<()>,
    // Whole after every write: read through the poison.
    tickets: Mutex<Tickets>,
    /// The stamps the world's imprints were laid from.
    revisions: Arc<StampRevisions>,
    /// The zones the game opened, saved with it.
    zones: Arc<ZoneHub>,
}

impl GameSaveHub {
    /// Creates a hub, a save's imprints written against what `revisions` holds when it is filed.
    pub fn new(revisions: Arc<StampRevisions>) -> Self {
        Self {
            requests: Channel::bounded(SAVE_BACKLOG, WhenFull::Reject),
            next: AtomicU64::new(1),
            writing: Mutex::new(()),
            tickets: Mutex::new(Tickets::default()),
            revisions,
            zones: Arc::default(),
        }
    }

    /// Returns the hub saving with each game the zones `zones` knows.
    ///
    /// One of [`install_game_saving`] saves those of the runtime's scene loads.
    pub fn with_zones(self, zones: Arc<ZoneHub>) -> Self {
        Self { zones, ..self }
    }

    /// Files `save` of `world` as it is now, and returns the ticket its outcome is filed under.
    ///
    /// The world is held as a photo: nothing of it is copied until it is written to. The
    /// studio's directives are read from `levels` as it is written.
    /// A save of the same file not started yet ends [`Replaced`](SaveEnd::Replaced).
    /// One filed while eight files wait fails at once.
    pub fn file(
        &self,
        world: &mut World,
        save: GameSave,
        levels: Arc<dyn LevelSource>,
        stamps: Arc<dyn StampSource + Send + Sync>,
    ) -> SaveTicket {
        let photo = Arc::new(world.photo());
        let zones = self.zones.game();
        let stamps = Arc::new(FrozenStamps::of(&self.revisions, stamps));
        let mut replaced_one = None;
        let mut tickets = self.tickets.lock_recovered();
        let ticket = SaveTicket(self.next.fetch_add(1, Ordering::Relaxed));
        let request = GameSaveRequest {
            ticket,
            save,
            photo,
            zones,
            stamps,
            levels,
        };
        let path = &request.save.path;
        let mut waiting = tickets.waiting.iter();
        let same = waiting.find(|(_, held)| request.supersedes(held));
        if let Some(replaced) = same.map(|(ticket, _)| *ticket) {
            replaced_one = tickets.waiting.remove(&replaced);
            tickets.end(replaced, Ok(SaveEnd::Replaced));
        } else if tickets.waiting.len() == SAVE_BACKLOG {
            let why = format!("{SAVE_BACKLOG} files are already waiting to be written");
            log::warn!("game save {}: {why}", path.display());
            tickets.end(ticket, Err(not_written(path, why)));
            return ticket;
        }
        tickets.waiting.insert(ticket, request.clone());
        // To the back, not in the place of the one replaced: two names of one
        // file are written in the order they were filed.
        let answered = self.take_answered(&tickets);
        self.requests.send(request);
        drop(tickets);
        answered.into_iter().chain(replaced_one).for_each(let_go);
        ticket
    }

    /// Files a save that cannot be made for `error`, and returns the ticket of that outcome.
    pub fn refuse(&self, error: SerializationServiceError) -> SaveTicket {
        log::warn!("game save: {error}");
        let ticket = SaveTicket(self.next.fetch_add(1, Ordering::Relaxed));
        self.tickets.lock_recovered().end(ticket, Err(error));
        ticket
    }

    /// Takes the outcome of the save filed as `ticket`: `None` while in flight, and once taken.
    ///
    /// The last 64 outcomes nobody took are kept.
    pub fn take_outcome(&self, ticket: SaveTicket) -> Option<GameSaveOutcome> {
        let mut tickets = self.tickets.lock_recovered();
        let at = tickets.ended.iter().position(|(ended, _)| *ended == ticket);
        tickets.ended.remove(at?).map(|(_, outcome)| outcome)
    }

    /// Returns whether the save filed as `ticket` is still in flight.
    pub fn is_pending(&self, ticket: SaveTicket) -> bool {
        let tickets = self.tickets.lock_recovered();
        tickets.waiting.contains_key(&ticket) || tickets.in_hand == Some(ticket)
    }

    /// Writes here and now every save filed and not started, in filing order.
    ///
    /// Those a background run took and has not come to are written too; the one it is
    /// writing is waited for.
    pub fn finish(&self) {
        let waiting: Vec<SaveTicket> = {
            let tickets = self.tickets.lock_recovered();
            tickets.waiting.keys().copied().collect()
        };
        for ticket in waiting {
            self.answer(ticket);
        }
        drop(self.writing.lock_recovered());
        let answered = self.take_answered(&self.tickets.lock_recovered());
        answered.into_iter().for_each(let_go);
    }

    /// Takes out of the channel the requests ended already: they would hold others' room.
    fn take_answered(&self, tickets: &Tickets) -> Vec<GameSaveRequest> {
        let waiting = &tickets.waiting;
        self.requests
            .retain(|held| waiting.contains_key(&held.ticket))
    }

    /// Writes the save filed as `ticket` and files its outcome, unless it has ended or started.
    fn answer(&self, ticket: SaveTicket) {
        let _one_at_a_time = self.writing.lock_recovered();
        let request = {
            let mut tickets = self.tickets.lock_recovered();
            let Some(request) = tickets.waiting.remove(&ticket) else {
                return;
            };
            tickets.in_hand = Some(ticket);
            request
        };
        let path = &request.save.path;
        // A stamp source or a component that panics fails this save alone.
        let outcome = catch_unwind(AssertUnwindSafe(|| write(&request))).unwrap_or_else(|panic| {
            let why = format!("saving panicked: {}", message(&*panic));
            Err(not_written(path, why))
        });
        // Not swallowed: a host that takes no outcome still sees it in the log.
        match &outcome {
            Ok(SaveEnd::Written(left_out)) => {
                for entry in left_out {
                    log::warn!("game save {}: {entry}", path.display());
                }
            }
            Ok(SaveEnd::Replaced) => {}
            Err(error) => log::warn!("game save {}: {error}", path.display()),
        }
        {
            let mut tickets = self.tickets.lock_recovered();
            tickets.in_hand = None;
            tickets.end(ticket, outcome);
        }
        let_go(request);
    }
}

impl GameSaving for GameSaveHub {
    fn save(&self, request: GameSaveRequest) {
        self.answer(request.ticket);
        let_go(request);
    }
}

/// The saves filed and not ended, and the outcomes not taken.
#[derive(Default)]
struct Tickets {
    /// Not started, in filing order; one a file at most.
    ///
    /// Held here as well as in the channel: a run may hold what it took for long.
    waiting: BTreeMap<SaveTicket, GameSaveRequest>,
    /// The one being written.
    in_hand: Option<SaveTicket>,
    /// In the order they ended.
    ended: VecDeque<(SaveTicket, GameSaveOutcome)>,
}

impl Tickets {
    fn end(&mut self, ticket: SaveTicket, outcome: GameSaveOutcome) {
        if self.ended.len() == OUTCOMES_KEPT {
            self.ended.pop_front();
        }
        self.ended.push_back((ticket, outcome));
    }
}

/// Writes the file `request` asks for, whole or not at all.
fn write(request: &GameSaveRequest) -> GameSaveOutcome {
    let GameSave { path, level, goal } = &request.save;
    let game = GameToSave {
        world: &request.photo,
        level: level.as_ref().map(|level| (level.id, &*level.file)),
        zones: &request.zones,
        levels: &*request.levels,
    };
    let (file, left_out) = SerializationService::write_game(game, *goal, &*request.stamps)?;
    write_save(path, &file)?;
    Ok(SaveEnd::Written(left_out))
}

/// Lets a request go, and with it, often, the last hold on columns the world has left.
///
/// A component whose drop panics there leaves the values it had not let go, and stops no one.
fn let_go(request: GameSaveRequest) {
    let name = request.save.path.display().to_string();
    if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(request))) {
        let why = message(&*panic);
        log::warn!("game save {name}: a component panicked as its photo was let go: {why}");
    }
}

/// Returns what a panic said.
fn message(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|why| (*why).to_owned());
    text.or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned())
}

fn not_written(path: &Path, why: String) -> SerializationServiceError {
    SerializationServiceError::NotWritten {
        path: path.to_owned(),
        error: std::io::Error::other(why),
    }
}

/// Installs in `runtime` a [`GameSaveHub`], its request channel and its [`GameSaving`].
///
/// The hub is held as `Arc<GameSaveHub>` for the hosts that file saves. With it come the
/// [`StampRevisions`] when none are installed. Each game is saved with the zones of the runtime's
/// scene loads: call after `install_scene_loading`. Replaces nothing installed.
pub fn install_game_saving(runtime: &mut Runtime) {
    if runtime.resources.get::<Arc<GameSaveHub>>().is_some() {
        return;
    }
    let mut hub = GameSaveHub::new(revisions_of(runtime));
    if let Some(loads) = runtime.resources.get::<Arc<SceneLoadHub>>() {
        hub = hub.with_zones(Arc::clone(loads.zones()));
    }
    let hub = Arc::new(hub);
    runtime.resources.insert(hub.requests.clone());
    let saving: Arc<dyn GameSaving> = Arc::clone(&hub) as Arc<dyn GameSaving>;
    runtime.resources.insert(saving);
    runtime.resources.insert(hub);
}
