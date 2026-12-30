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

//! The zones of a game: what a save is given, and what a load gives back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;

use crate::scene::ZoneSheet;

/// The zones a game opened, and the travellers it met.
#[derive(Debug, Clone, Default)]
pub struct GameZones {
    /// Those in the world, in the order opened.
    pub open: Vec<OpenZone>,
    /// What each zone left keeps.
    pub closed: BTreeMap<ZoneId, Arc<ZoneSheet>>,
    /// Every traveller the game had, dead or alive.
    pub met: BTreeSet<PersistentId>,
}

/// A zone in the world.
#[derive(Debug, Clone)]
pub struct OpenZone {
    /// The zone.
    pub zone: ZoneId,
    /// The level it was opened from.
    pub level: AssetUUID,
    /// The level's file, as the zone was opened from it: what its sheet is written against.
    pub file: Arc<SceneFile>,
}
