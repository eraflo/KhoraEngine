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

//! What a zone left keeps: how it differs from its level, written by whoever needs it first.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::event::Supersedes;
use khora_core::scene::SceneFile;
use khora_core::sync::LockExt;

use super::level::ZoneLevel;
use crate::ecs::{DetachedZone, EntityDirectory, Sleepers, World, WorldPhoto};
use crate::scene::elsewhere::{Bearers, Elsewhere};
use crate::scene::record::ReportEntry;
use crate::scene::save::capture_save_among;
use crate::scene::{
    read_save_file, read_scene_file, write_save_file, CompactEncoding, SaveRecord, StampSource,
};

/// How a zone left differs from the level it was opened from.
///
/// It holds the zone as it was until it is written, on any thread, and its bytes from then on.
pub struct ZoneSheet {
    zone: ZoneId,
    level: AssetUUID,
    /// The zone's entities, as they fell asleep.
    sleepers: Sleepers,
    /// Held by whoever writes it: once, whoever asks. Taken before `state`.
    writing: Mutex<()>,
    // Whole after every write: read through the poison. Never held across a call out.
    state: Mutex<State>,
}

impl ZoneSheet {
    /// Creates the sheet of `zone` as it is, over the level `file` holds, known as `level`.
    ///
    /// Nothing is written yet, and no value is copied. `stamps` are those its imprints were
    /// laid from, and `directory` who the entities outside the zone are.
    pub fn of(
        zone: &DetachedZone,
        level: AssetUUID,
        file: Arc<SceneFile>,
        stamps: Arc<dyn StampSource + Send + Sync>,
        directory: EntityDirectory,
    ) -> Self {
        let left = Left {
            photo: zone.to_world(),
            file,
            stamps,
            directory,
        };
        Self {
            zone: zone.zone(),
            level,
            sleepers: zone.sleepers(),
            writing: Mutex::new(()),
            state: Mutex::new(State::Unwritten {
                left: Arc::new(left),
                problem: None,
            }),
        }
    }

    /// Returns the level the zone was opened from.
    pub fn level(&self) -> AssetUUID {
        self.level
    }

    /// Writes the sheet, and lets go of the zone it was read from; does nothing once written.
    ///
    /// # Errors
    ///
    /// Why it cannot be written; it holds the zone still, to be written later.
    pub fn write(&self) -> Result<(), String> {
        let _once = self.writing.lock_recovered();
        let left = match &*self.state.lock_recovered() {
            State::Unwritten { left, .. } => Arc::clone(left),
            State::Written(_) => return Ok(()),
        };
        // A component or a stamp source that panics fails this sheet alone.
        let written = catch_unwind(AssertUnwindSafe(|| self.written(&left)));
        let written = written.unwrap_or_else(|panic| Err(said(&*panic)));
        // Not swallowed: nobody takes the outcome of a sheet written off the frame.
        match &written {
            Ok(written) => {
                for entry in &written.left_out {
                    log::warn!("{:?} was left: {entry}", self.zone);
                }
            }
            Err(why) => log::warn!("{:?} was left, and cannot be written yet: {why}", self.zone),
        }
        let (state, outcome) = match written {
            Ok(written) => (State::Written(Arc::new(written)), Ok(())),
            Err(why) => {
                let problem = Some(why.clone());
                let left = Arc::clone(&left);
                (State::Unwritten { left, problem }, Err(why))
            }
        };
        let former = std::mem::replace(&mut *self.state.lock_recovered(), state);
        // Often the last hold on what the zone held: a component whose drop panics stops no one.
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop((former, left)))) {
            let why = said(&*panic);
            log::warn!("a component panicked as a zone left was let go: {why}");
        }
        outcome
    }

    /// Returns whether the sheet is written.
    pub fn is_written(&self) -> bool {
        matches!(&*self.state.lock_recovered(), State::Written(_))
    }

    /// Returns why the sheet could not be written, the last time it was tried.
    pub fn problem(&self) -> Option<String> {
        match &*self.state.lock_recovered() {
            State::Unwritten { problem, .. } => problem.clone(),
            State::Written(_) => None,
        }
    }

    /// Returns what the sheet left out, once written: a value only this session holds.
    pub fn left_out(&self) -> Vec<ReportEntry> {
        match &*self.state.lock_recovered() {
            State::Unwritten { .. } => Vec::new(),
            State::Written(written) => written.left_out.clone(),
        }
    }

    /// Returns the identities of the entities outside the zone that its values name, once written.
    pub fn elsewhere(&self) -> Vec<PersistentId> {
        match &*self.state.lock_recovered() {
            State::Unwritten { .. } => Vec::new(),
            State::Written(written) => written.elsewhere.clone(),
        }
    }

    /// Returns the travellers its values name by their name, once written.
    pub(super) fn bearers(&self) -> Bearers {
        match &*self.state.lock_recovered() {
            State::Unwritten { .. } => Bearers::default(),
            State::Written(written) => Arc::clone(&written.bearers),
        }
    }

    /// Gives `world` back the ids of the zone still asleep.
    pub fn forget(&self, world: &mut World) {
        world.let_sleepers_go(self.sleepers.number, |_| true);
    }

    pub(super) fn sleepers(&self) -> &Sleepers {
        &self.sleepers
    }

    /// Returns what the sheet holds, written first when it was not.
    ///
    /// # Errors
    ///
    /// Why it cannot be written, or read back.
    pub(super) fn read(&self) -> Result<SaveRecord, String> {
        self.write()?;
        let written = match &*self.state.lock_recovered() {
            State::Written(written) => Arc::clone(written),
            State::Unwritten { .. } => return Err("it is not written".to_owned()),
        };
        read_save_file(&written.file).map_err(|error| error.to_string())
    }

    /// Returns the sheet of `left` written.
    fn written(&self, left: &Left) -> Result<Written, String> {
        let stamps = &*left.stamps;
        let level = read_scene_file(&left.file).map_err(|error| error.to_string())?;
        let level = ZoneLevel::read(&level, self.zone, stamps);
        let (level, _) = level.map_err(|failure| failure.message)?;
        let elsewhere = Elsewhere::of(&left.directory, None, Bearers::default());
        let below = level.of_the_zone();
        let save = capture_save_among(&left.photo, self.level, &below, stamps, Some(&elsewhere));
        let (save, left_out) = save.map_err(|error| error.to_string())?;
        let file = write_save_file(&save, &CompactEncoding).map_err(|error| error.to_string())?;
        let named = elsewhere.into_named().into_iter();
        let identity = |entity| left.directory.identity_of(entity);
        let named: Vec<_> = named
            .filter_map(|(id, entity)| Some((id, identity(entity?)?)))
            .collect();
        let bearers = named.iter().copied().filter(|(id, own)| id != own);
        Ok(Written {
            file,
            left_out,
            bearers: Arc::new(bearers.collect()),
            elsewhere: named.iter().map(|(_, own)| *own).collect(),
        })
    }
}

impl std::fmt::Debug for ZoneSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneSheet")
            .field("zone", &self.zone)
            .field("level", &self.level)
            .field("is_written", &self.is_written())
            .finish_non_exhaustive()
    }
}

enum State {
    Unwritten {
        left: Arc<Left>,
        /// Why it could not be written, the last time it was tried.
        problem: Option<String>,
    },
    Written(Arc<Written>),
}

/// A zone as it was left, and what its sheet is written against.
struct Left {
    photo: WorldPhoto,
    /// The level's file, as the zone was opened from it.
    file: Arc<SceneFile>,
    stamps: Arc<dyn StampSource + Send + Sync>,
    /// Who the entities outside it were.
    directory: EntityDirectory,
}

struct Written {
    file: SceneFile,
    left_out: Vec<ReportEntry>,
    /// The identities of the entities outside the zone that its values name.
    elsewhere: Vec<PersistentId>,
    bearers: Bearers,
}

/// A zone's sheet filed to be written off the frame.
#[derive(Debug, Clone)]
pub struct ZoneSheetRequest {
    /// The zone left.
    pub zone: ZoneId,
    /// How many entities it held.
    pub entities: usize,
    /// The sheet to write.
    pub sheet: Arc<ZoneSheet>,
}

impl Supersedes for ZoneSheetRequest {}

/// Returns what a panic said.
pub(super) fn said(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|why| (*why).to_owned());
    let text = text.or_else(|| panic.downcast_ref::<String>().cloned());
    let text = text.unwrap_or_else(|| "no message".to_owned());
    format!("reading a value panicked: {text}")
}
