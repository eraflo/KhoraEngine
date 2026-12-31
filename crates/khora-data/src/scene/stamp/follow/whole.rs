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

//! A follow done as a save and a load would: the whole scene at once.

use std::collections::HashMap;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ReservationHold;

use super::super::super::apply::LoadFailure;
use super::super::super::capture::capture_world;
use super::super::super::reconcile::{Bringing, Naming, Reconciliation};
use super::super::super::record::ReportEntry;
use super::super::super::scene_record::SceneRecord;
use super::super::{collapse, expand_reporting, SaveError, StampRevisions, StampSource};
use crate::ecs::World;

/// The stamps `read`, the others as the world's imprints stand on them.
struct Standing<'r> {
    read: HashMap<AssetUUID, Arc<SceneRecord>>,
    revisions: &'r StampRevisions,
}

impl StampSource for Standing<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let record = self.read.get(&id).cloned();
        record
            .or_else(|| self.revisions.held(id))
            .map(|record| SceneRecord::clone(&record))
            .ok_or_else(|| "no imprint was laid from it".to_owned())
    }
}

/// Reads what brings all of `world` to the stamps `read`, as saving it and loading it would.
///
/// For moves only the whole scene can settle: two imprints that close a loop together.
/// It costs a pass over the scene.
///
/// # Errors
/// The world cannot be written down, or not be read back.
pub(super) fn followed_whole(
    world: &World,
    hold: &ReservationHold,
    read: HashMap<AssetUUID, Arc<SceneRecord>>,
    revisions: &StampRevisions,
) -> Result<(Reconciliation, Bringing, Vec<ReportEntry>), LoadFailure> {
    let as_laid = Standing {
        read: HashMap::new(),
        revisions,
    };
    let unwritten = |error: SaveError| LoadFailure::new(error.to_string());
    let from = capture_world(world).map_err(unwritten)?;
    let scene = collapse(&from, &as_laid).map_err(unwritten)?;
    let (_, known) = expand_reporting(&scene, &as_laid)?;
    let (to, mut said) = expand_reporting(&scene, &Standing { read, revisions })?;
    // What the merges disagreed on before the edit was said already.
    said.retain(|entry| !known.contains(entry));
    let whole = Reconciliation::between(&from, &to, &world.load_catalog())?;
    let bringing = whole.read(world, hold, &Naming::same())?;
    Ok((whole, bringing, said))
}
