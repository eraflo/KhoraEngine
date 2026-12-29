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

//! A game's checkpoints: the world laid under a sheet, gone back to at a frame's boundary.
//!
//! A return is filed, and done by the `scene_intake` `DataSystem` in its turn among the
//! scene loads. See the book: concepts/saves.md, "Checkpoints".

mod checkpoint;
mod config;
mod refused;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use khora_core::event::discard_session_mail;
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::ecs::{SheetId, World};
use khora_data::scene::loading::{LoadTicket, SceneLoadRequest};
use khora_data::scene::HeldStamps;

use crate::scene_loads::SceneLoadHub;
use crate::zones::{ZoneHub, Zones};

pub use checkpoint::Checkpoint;
pub use config::CheckpointConfig;
pub use refused::CheckpointRefused;

/// The checkpoints of the world an engine runs, and the returns filed and not done yet.
///
/// Its lock is a leaf: held only to file, look up or take, never while the world or the
/// loads' hub is reached.
pub struct CheckpointHub {
    /// The loads a return waits for; `None` when no engine runs the world.
    loads: Option<Arc<SceneLoadHub>>,
    /// The zones kept with each checkpoint.
    zones: Arc<ZoneHub>,
    // Whole after every write: read through the poison.
    state: Mutex<State>,
}

impl CheckpointHub {
    /// Returns a hub with nothing filed, whose returns wait for the loads of `loads`.
    ///
    /// Without `loads`, no engine runs the world: every gesture is done at the call.
    pub fn new(config: CheckpointConfig, loads: Option<Arc<SceneLoadHub>>) -> Self {
        let state = State {
            config,
            ..State::default()
        };
        let zones = loads.as_ref().map(|loads| Arc::clone(loads.zones()));
        Self {
            zones: zones.unwrap_or_default(),
            loads,
            state: Mutex::new(state),
        }
    }

    /// Returns the hub keeping `zones` with each checkpoint, and putting them back on a return.
    ///
    /// One given loads keeps theirs already.
    pub fn with_zones(self, zones: Arc<ZoneHub>) -> Self {
        Self { zones, ..self }
    }

    /// Bounds the checkpoints by `config` from now on; those laid stay.
    pub fn configure(&self, config: CheckpointConfig) {
        self.state.lock_recovered().config = config;
    }

    /// Lays a checkpoint: `world` as it is now, or once back where a return filed before leads.
    ///
    /// # Errors
    ///
    /// [`CheckpointRefused::TooMany`] past the configured number.
    pub fn lay(&self, world: &mut World) -> Result<(), CheckpointRefused> {
        let max = self.state.lock_recovered().config.max_laid;
        if self.laid(world) >= max {
            return Err(CheckpointRefused::TooMany { max });
        }
        let asked = self.next_ticket();
        if !self.wait_behind_a_return(Gesture::Lay { asked }) {
            self.lay_now(world, asked);
        }
        Ok(())
    }

    /// Files a return of `world` to the checkpoint laid last, which stays laid.
    ///
    /// Done at the next frame's boundary, once every scene load filed before it
    /// landed. Returns `false`, filing nothing, with no checkpoint to go back to.
    pub fn go_back(&self, world: &mut World) -> bool {
        if self.laid(world) == 0 {
            return false;
        }
        match &self.loads {
            Some(loads) => {
                let after = loads.next_ticket();
                let mut state = self.state.lock_recovered();
                state.filed.push_back(Gesture::GoBack { after });
            }
            None => self.wipe(world, None),
        }
        true
    }

    /// Keeps what `world` became since the checkpoint laid last, which is forgotten.
    ///
    /// Returns `false` with none laid.
    pub fn keep(&self, world: &mut World) -> bool {
        if self.laid(world) == 0 {
            return false;
        }
        if !self.wait_behind_a_return(Gesture::Keep) {
            self.keep_now(world);
        }
        true
    }

    /// Forgets every checkpoint laid on `world` and every gesture filed; `world` stays as it is.
    ///
    /// Call it before `world` becomes another level.
    pub fn forget_all(&self, world: &mut World) {
        let mut state = self.state.lock_recovered();
        let forgotten = (
            std::mem::take(&mut state.filed),
            std::mem::take(&mut state.beside),
            std::mem::take(&mut state.landed),
        );
        drop(state);
        while world.press_sheet().is_some() {}
        drop(forgotten);
    }

    /// Returns how many checkpoints are laid on `world`, once everything filed is done.
    pub fn laid(&self, world: &World) -> usize {
        let state = self.state.lock_recovered();
        let laid = world.laid_sheets().count();
        state
            .filed
            .iter()
            .fold(laid, |laid, gesture| match gesture {
                Gesture::Lay { .. } => laid + 1,
                Gesture::GoBack { .. } => laid,
                Gesture::Keep => laid.saturating_sub(1),
            })
    }

    /// Returns the checkpoint laid first on `world`; `None` with none laid.
    pub fn first_laid<'w>(&self, world: &'w World) -> Option<Checkpoint<'w>> {
        let (sheet, photo) = world.laid_sheets().next()?;
        let state = self.state.lock_recovered();
        let beside = state.beside.get(&sheet);
        Some(Checkpoint {
            photo,
            stamps: beside.and_then(|beside| beside.stamps.clone()),
        })
    }

    /// Returns whether a return is filed and not done yet.
    pub fn is_returning(&self) -> bool {
        self.next_return().is_some()
    }

    /// Returns the ticket every load must have landed before, for the return filed first.
    pub(crate) fn next_return(&self) -> Option<LoadTicket> {
        // Nothing waits but behind a return: one filed comes first.
        match self.state.lock_recovered().filed.front()? {
            Gesture::GoBack { after } => Some(*after),
            Gesture::Lay { .. } | Gesture::Keep => None,
        }
    }

    /// Does the return filed first, then what waited behind it, up to the next return.
    pub(crate) fn go_back_now(&self, world: &mut World, runtime: Option<&Runtime>) {
        let mut next = self.state.lock_recovered().filed.pop_front();
        if let Some(Gesture::GoBack { .. }) = next {
            self.wipe(world, runtime);
            next = self.pop_waiting();
        }
        while let Some(gesture) = next {
            match gesture {
                Gesture::Lay { asked } => self.lay_now(world, asked),
                Gesture::Keep => self.keep_now(world),
                Gesture::GoBack { .. } => {}
            }
            next = self.pop_waiting();
        }
    }

    /// Notes that the load `request` landed, for a return to when it was in flight.
    pub(crate) fn note_landed(&self, request: SceneLoadRequest) {
        let mut state = self.state.lock_recovered();
        let mut beside = state.beside.values();
        if beside.any(|beside| beside.in_flight.contains(&request.ticket)) {
            state.landed.insert(request.ticket, request);
        }
    }

    /// Files `gesture` behind a return filed and not done; `false` when there is none.
    fn wait_behind_a_return(&self, gesture: Gesture) -> bool {
        let mut state = self.state.lock_recovered();
        let waits = !state.filed.is_empty();
        if waits {
            state.filed.push_back(gesture);
        }
        waits
    }

    /// Takes the gesture filed first, unless it is a return: that one waits for its loads.
    fn pop_waiting(&self) -> Option<Gesture> {
        let mut state = self.state.lock_recovered();
        match state.filed.front()? {
            Gesture::GoBack { .. } => None,
            Gesture::Lay { .. } | Gesture::Keep => state.filed.pop_front(),
        }
    }

    /// Returns the ticket of the next load filed, `None` without loads.
    fn next_ticket(&self) -> Option<LoadTicket> {
        self.loads.as_ref().map(|loads| loads.next_ticket())
    }

    /// Lays a checkpoint on `world`, asked for before the load of ticket `asked` was filed.
    fn lay_now(&self, world: &mut World, asked: Option<LoadTicket>) {
        let loads = self.loads.as_ref();
        let mut in_flight = loads.map(|loads| loads.in_flight()).unwrap_or_default();
        // Filed since: not of the moment laid, though in flight now.
        if let Some(asked) = asked {
            in_flight.split_off(&asked);
        }
        let beside = Beside {
            stamps: loads.map(|loads| loads.revisions().held_now()),
            in_flight,
            zones: self.zones.known(),
        };
        let sheet = world.lay_sheet();
        self.state.lock_recovered().beside.insert(sheet, beside);
    }

    fn keep_now(&self, world: &mut World) {
        let kept = world.press_sheet();
        let mut state = self.state.lock_recovered();
        let State { beside, landed, .. } = &mut *state;
        let forgotten = kept.and_then(|sheet| beside.remove(&sheet));
        let forgotten_loads = landed.extract_if(.., |ticket, _| {
            !beside.values().any(|b| b.in_flight.contains(ticket))
        });
        let forgotten_loads: Vec<_> = forgotten_loads.collect();
        // Dropped past the lock.
        drop(state);
        drop((forgotten, forgotten_loads));
    }

    /// Puts `world` back as it was at the checkpoint laid last, and what goes with it.
    fn wipe(&self, world: &mut World, runtime: Option<&Runtime>) {
        let Some((sheet, _)) = world.laid_sheets().next_back() else {
            return;
        };
        let (beside, landed) = self.state.lock_recovered().taken_back(sheet);
        let (stamps, zones) = beside.map_or_else(Default::default, |b| (b.stamps, b.zones));
        if let Some(loads) = &self.loads {
            if let Some(stamps) = stamps {
                loads.revisions().put_back(&stamps);
            }
            for request in landed {
                loads.file_again(request);
            }
        }
        let loads = self.loads.as_ref();
        let is_pending = |ticket| loads.is_some_and(|loads| loads.is_pending(ticket));
        let left_since = self.zones.go_back(zones, is_pending);
        // What was sent since belongs to no moment any more.
        if let Some(runtime) = runtime {
            discard_session_mail(runtime);
        }
        // Last: dropping a component of the time undone may panic.
        let relaid = world
            .wipe_sheet()
            .map_or_else(Vec::new, |wiped| wiped.relaid);
        for report in relaid {
            log::warn!(
                "gone back to a checkpoint laid before `{}` was edited: {} value(s) not kept",
                report.component,
                report.lost.len()
            );
        }
        left_since.forget(world);
    }
}

/// What the lock holds.
#[derive(Default)]
struct State {
    config: CheckpointConfig,
    /// Empty, or a return and what was asked after it, in the order asked.
    filed: VecDeque<Gesture>,
    beside: HashMap<SheetId, Beside>,
    /// The loads in flight when a checkpoint was laid that landed since, by ticket.
    landed: BTreeMap<LoadTicket, SceneLoadRequest>,
}

impl State {
    /// Returns what went with `sheet`, and takes the loads in flight then that landed since.
    fn taken_back(&mut self, sheet: SheetId) -> (Option<Beside>, Vec<SceneLoadRequest>) {
        let Some(beside) = self.beside.get(&sheet) else {
            return (None, Vec::new());
        };
        let landed = beside.in_flight.iter();
        let landed = landed.filter_map(|ticket| self.landed.remove(ticket));
        (Some(beside.clone()), landed.collect())
    }
}

/// What a game asks of its checkpoints, waiting for a frame's boundary.
#[derive(Debug, Clone, Copy)]
enum Gesture {
    Lay {
        /// The first load filed after it; `None` without loads.
        asked: Option<LoadTicket>,
    },
    GoBack {
        /// The loads of an earlier ticket land first.
        after: LoadTicket,
    },
    Keep,
}

/// What goes with a checkpoint outside the world.
#[derive(Clone)]
struct Beside {
    /// The stamps the world's imprints were laid from; `None` without loads.
    stamps: Option<HeldStamps>,
    /// The scene loads filed and not landed.
    in_flight: BTreeSet<LoadTicket>,
    zones: Zones,
}

/// Installs in `runtime` a [`CheckpointHub`], as `Arc<CheckpointHub>`.
///
/// It is bounded by the runtime's [`CheckpointConfig`], the default without one.
/// Call after `install_scene_loading`. Replaces nothing installed.
pub fn install_checkpoints(runtime: &mut Runtime) {
    if runtime.resources.get::<Arc<CheckpointHub>>().is_some() {
        return;
    }
    let config = runtime.resources.get::<CheckpointConfig>();
    let config = config.copied().unwrap_or_default();
    let loads = runtime.resources.get::<Arc<SceneLoadHub>>().cloned();
    let hub = Arc::new(CheckpointHub::new(config, loads));
    runtime.resources.insert(hub);
}
