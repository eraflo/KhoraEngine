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

//! Scene loads prepared off the frame and committed at a frame's boundary.
//!
//! A [`PreparedLoad`] leases the world's components as they were; a load whose
//! lease broke is abandoned and filed again. See the book: concepts/the-frame.md, "Startup, once".

use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{ReservationHold, ZoneId};
use khora_core::event::{Channel, Supersedes};
use khora_core::lane::{Lease, Staged};
use khora_core::scene::SceneFile;

pub use khora_core::scene::LoadTicket;

use super::apply::Prepared;
use crate::scene::record::ReportEntry;
use crate::scene::save::{GameZones, SceneLoadError};
use crate::scene::stamp::StampSource;
use crate::scene::zone::{LevelSource, ZoneSheet};

/// Where a scene load's bytes come from, fetched off the frame.
pub trait SceneFetch: Send + Sync {
    /// Returns the scene file's bytes, read off the frame.
    ///
    /// # Errors
    ///
    /// Why the bytes cannot be read.
    fn fetch(&self) -> Result<Vec<u8>, String>;
}

/// The bytes a scene load reads.
#[derive(Clone)]
pub enum SceneSource {
    /// The scene file's bytes, at hand.
    Bytes(Arc<[u8]>),
    /// The scene file's bytes, fetched off the frame.
    Fetch(Arc<dyn SceneFetch>),
}

impl std::fmt::Debug for SceneSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bytes(bytes) => write!(f, "Bytes({} bytes)", bytes.len()),
            Self::Fetch(_) => f.write_str("Fetch"),
        }
    }
}

/// What a scene load does to the world.
#[derive(Clone)]
pub enum LoadKind {
    /// Brings the scene in beside what the world holds.
    Add(SceneSource),
    /// Replaces everything the world holds with the scene.
    Replace(SceneSource),
    /// Replaces everything the world holds with the game `save` holds, its zones with it.
    Game {
        /// The game save file.
        save: SceneSource,
        /// The level the game itself must have been saved over, and its scene file; `None`
        /// when all of it is in zones.
        level: Option<(AssetUUID, SceneSource)>,
        /// Where the levels of the zones it had open are read from.
        levels: Arc<dyn LevelSource>,
        /// The stamps and levels to load it without.
        without: Vec<AssetUUID>,
    },
    /// Opens a level as a zone, beside what the world holds.
    Zone {
        /// The zone it opens as.
        zone: ZoneId,
        /// The level it is opened from.
        level: AssetUUID,
        /// Where that level, and those its guests came from, are read from.
        levels: Arc<dyn LevelSource>,
    },
}

impl std::fmt::Debug for LoadKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Add(source) => f.debug_tuple("Add").field(source).finish(),
            Self::Replace(source) => f.debug_tuple("Replace").field(source).finish(),
            Self::Game { save, level, .. } => (f.debug_struct("Game"))
                .field("save", save)
                .field("level", level)
                .finish_non_exhaustive(),
            Self::Zone { zone, level, .. } => (f.debug_struct("Zone"))
                .field("zone", zone)
                .field("level", level)
                .finish_non_exhaustive(),
        }
    }
}

/// A scene load filed to be prepared off the frame.
pub struct SceneLoadRequest {
    /// What its outcome is filed under.
    pub ticket: LoadTicket,
    /// What the load does, and what it reads.
    pub kind: LoadKind,
    /// Where the stamps the scene links to are read from.
    pub stamps: Arc<dyn StampSource + Send + Sync>,
    /// The ids the load reserves are held by, when the host gave one; a new
    /// hold from the world's reserver otherwise.
    pub hold: Option<ReservationHold>,
}

impl Clone for SceneLoadRequest {
    /// The same load, without the hold — which holds ids for one load only:
    /// the copy reserves through a new hold when it is prepared.
    fn clone(&self) -> Self {
        Self {
            ticket: self.ticket,
            kind: self.kind.clone(),
            stamps: Arc::clone(&self.stamps),
            hold: None,
        }
    }
}

impl std::fmt::Debug for SceneLoadRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneLoadRequest")
            .field("ticket", &self.ticket)
            .field("kind", &self.kind)
            .field("hold", &self.hold.is_some())
            .finish()
    }
}

impl Supersedes for SceneLoadRequest {}

/// What a load abandoned at a frame's boundary files again: its request, on
/// the channel it was taken from, ahead of those filed since.
pub struct Refile {
    /// The channel the request was taken from.
    pub requests: Channel<SceneLoadRequest>,
    /// The request, filed again with the hold of the load abandoned.
    pub request: SceneLoadRequest,
}

/// A scene load prepared off the frame, staged for a frame's boundary to commit.
pub struct PreparedLoad {
    /// The ticket of the request it answers.
    pub ticket: LoadTicket,
    /// Whether it replaces everything the world holds.
    pub replaces: bool,
    /// What was read; why nothing was, when it failed.
    pub outcome: Result<ReadLoad, SceneLoadError>,
    /// The generation of the [`StampRevisions`](crate::scene::StampRevisions) its stamps were read at.
    pub read_at: u64,
    /// The stamps and levels the zone it opens was read without.
    pub without: Vec<AssetUUID>,
    /// What to file again should it be abandoned.
    pub refile: Option<Refile>,
}

impl std::fmt::Debug for PreparedLoad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedLoad")
            .field("ticket", &self.ticket)
            .field("replaces", &self.replaces)
            .field("prepared", &self.outcome.is_ok())
            .finish()
    }
}

impl Supersedes for PreparedLoad {}

impl Staged for PreparedLoad {
    /// Files its request again, ahead of any filed since, with the hold of its reserved ids.
    ///
    /// The load is then prepared afresh against the world as it is, reusing those ids.
    fn abandon(self) {
        let Self {
            outcome, refile, ..
        } = self;
        let hold = outcome.ok().map(|read| read.prepared.into_hold());
        if let Some(Refile {
            requests,
            mut request,
        }) = refile
        {
            request.hold = hold;
            // Given back as a taken request is, past the channel's bound: a
            // load filed is never lost for being prepared again.
            requests.restore(vec![request]);
        }
    }
}

/// What a load read, for its landing to add and to note.
pub struct ReadLoad {
    /// What it adds to the world.
    pub prepared: Prepared,
    /// What reading its file adapted before the prepare (stamp expansion, merges).
    pub left_out: Vec<ReportEntry>,
    /// What it says of the zones.
    pub zones: ReadZones,
}

/// What a load says of the zones, noted as it lands.
pub enum ReadZones {
    /// Nothing: it is no game, and opens no zone.
    None,
    /// It is a game: its zones take the place of those there are.
    Game(Box<GameZones>),
    /// It opens a zone.
    Opening {
        /// The zone's level, as it was read.
        file: Arc<SceneFile>,
        /// What the zone kept when it was left, which it was read over.
        sheet: Option<Arc<ZoneSheet>>,
    },
}

/// What prepares a scene load off the frame: the runtime's, read by the
/// `loading` family's lanes.
pub trait SceneLoading: Send + Sync {
    /// Prepares `request`, and the lease the result holds to: it breaks when
    /// the world's components change before the load commits.
    fn prepare_leased(&self, request: SceneLoadRequest) -> (PreparedLoad, Option<Lease>);
}
