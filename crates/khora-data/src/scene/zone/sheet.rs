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
use crate::ecs::{DetachedZone, EntityDirectory, Fates, Sleepers, World, WorldPhoto};
use crate::scene::dormant::gaps_in;
use crate::scene::elsewhere::SheetNames;
use crate::scene::record::ReportEntry;
use crate::scene::save::{SavedZone, WrittenSheet};
use crate::scene::stamp::Without;
use crate::scene::{
    read_save_file, read_scene_file, Away, CompactEncoding, SaveRecord, SceneEncoding, StampSource,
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
            back: Vec::new(),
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

    /// Returns the sheet, not written yet, told of those that came back to the zone from
    /// elsewhere: the ones its level lacks are away from it still.
    pub fn with_back(mut self, back: Vec<Arc<Away>>) -> Self {
        let state = self.state.get_mut();
        let state = state.unwrap_or_else(std::sync::PoisonError::into_inner);
        if let State::Unwritten { left, .. } = state {
            if let Some(left) = Arc::get_mut(left) {
                left.back = back;
            }
        }
        self
    }

    /// Creates the sheet of `zone` read back from a saved game: `file`, which names `names`.
    ///
    /// `sleepers` are those of its entities something else in the game names.
    pub(in crate::scene) fn of_file(
        saved: &SavedZone,
        file: SceneFile,
        names: SheetNames,
        sleepers: Sleepers,
    ) -> Self {
        let written = WrittenSheet {
            file,
            left_out: Vec::new(),
            names,
            drawn: saved.guests.clone(),
            whole: Vec::new(),
            // The game keeps them already.
            gone: Vec::new(),
        };
        Self {
            zone: saved.zone,
            level: saved.level,
            sleepers,
            writing: Mutex::new(()),
            state: Mutex::new(State::Written(Arc::new(written))),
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
        let written = catch_unwind(AssertUnwindSafe(|| left.written(self.zone, self.level)));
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
            State::Written(written) => written.names.values().copied().collect(),
        }
    }

    /// Returns the entities the sheet draws, not its level, once written; for one read from a
    /// saved game, those that came from another level alone.
    pub(in crate::scene) fn drawn(&self) -> Vec<PersistentId> {
        match &*self.state.lock_recovered() {
            State::Unwritten { .. } => Vec::new(),
            State::Written(written) => written.drawn.clone(),
        }
    }

    /// Returns those that came from its level and are not of it, as far as is known: until it
    /// is written, those told as it was left alone.
    pub(in crate::scene) fn gone(&self) -> Vec<Arc<Away>> {
        match &*self.state.lock_recovered() {
            State::Unwritten { left, .. } => left.back.clone(),
            State::Written(written) => written.gone.clone(),
        }
    }

    /// Returns what the sheet did of its level's own; nothing for one that cannot be written
    /// or read, which its opening tells.
    pub(in crate::scene) fn fates(&self) -> Fates {
        let read = self.read();
        read.map_or_else(|_| Fates::default(), |(save, _)| save.sheet.fates())
    }

    /// Gives `world` back the ids of the zone still asleep.
    pub fn forget(&self, world: &mut World) {
        world.let_sleepers_go(self.sleepers.number, |_| true);
    }

    pub(in crate::scene) fn sleepers(&self) -> &Sleepers {
        &self.sleepers
    }

    /// Returns the sheet as it is written, written first when it was not.
    ///
    /// # Errors
    ///
    /// Why it cannot be written.
    pub(in crate::scene) fn written(&self) -> Result<Arc<WrittenSheet>, String> {
        self.write()?;
        match &*self.state.lock_recovered() {
            State::Written(written) => Ok(Arc::clone(written)),
            State::Unwritten { .. } => Err("it is not written".to_owned()),
        }
    }

    /// Returns what the sheet holds and whom it names, written first when it was not.
    ///
    /// # Errors
    ///
    /// Why it cannot be written, or read back.
    pub(super) fn read(&self) -> Result<(SaveRecord, SheetNames), String> {
        let written = self.written()?;
        let save = read_save_file(&written.file).map_err(|error| error.to_string())?;
        Ok((save, Arc::clone(&written.names)))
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
    Written(Arc<WrittenSheet>),
}

/// A zone as it was left, and what its sheet is written against.
struct Left {
    photo: WorldPhoto,
    /// The level's file, as the zone was opened from it.
    file: Arc<SceneFile>,
    stamps: Arc<dyn StampSource + Send + Sync>,
    /// Who the entities outside it were.
    directory: EntityDirectory,
    /// Those that came back to it from elsewhere.
    back: Vec<Arc<Away>>,
}

impl Left {
    fn written(&self, zone: ZoneId, level: AssetUUID) -> Result<WrittenSheet, String> {
        let (stamps, over) = (&*self.stamps, (level, &*self.file));
        write_zone(
            &self.photo,
            zone,
            over,
            &self.directory,
            &self.back,
            stamps,
            &CompactEncoding,
        )
    }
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

/// Writes what was done in `zone`, whose entities alone `world` holds, with `encoding`.
///
/// `over` is the level it was opened from and its file as it was then; the entities outside it
/// are who `directory` says, and `back` those that came back to it.
///
/// # Errors
///
/// Why it cannot be written.
pub(in crate::scene) fn write_zone(
    world: &World,
    zone: ZoneId,
    over: (AssetUUID, &SceneFile),
    directory: &EntityDirectory,
    back: &[Arc<Away>],
    stamps: &dyn StampSource,
    encoding: &dyn SceneEncoding,
) -> Result<WrittenSheet, String> {
    let (level, file) = over;
    let read = read_scene_file(file).map_err(|error| error.to_string())?;
    let without = Without::new(stamps, gaps_in(world, Some(zone)));
    let read = ZoneLevel::read(&read, Some(zone), &without);
    let (read, _) = read.map_err(|failure| failure.message)?;
    let over = Some((level, &read));
    let written = WrittenSheet::of(world, over, directory, back, stamps, encoding);
    written.map_err(|error| error.to_string())
}

/// Returns what a panic said.
pub(in crate::scene) fn said(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(|why| (*why).to_owned());
    let text = text.or_else(|| panic.downcast_ref::<String>().cloned());
    let text = text.unwrap_or_else(|| "no message".to_owned());
    format!("reading a value panicked: {text}")
}
