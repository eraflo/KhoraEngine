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

//! Those a save notes among the ones that left their level, and that are back in it.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};

use super::draft::{key_of, Draft};
use super::project::Project;
use crate::scene::load::pages::{component, components_of};
use crate::scene::sheet::{children_of, named_by, PARENT};
use crate::scene::zone::kept;
use crate::scene::{collapse, write_scene_file, Away, CompactEncoding};

/// Has no one gone from `level`, that of `place`, be noted as having left with those of `ids`, nor
/// with what hangs from them, that are back.
///
/// Their level alone says whom they hang from, once a directive undid what the player said of it:
/// noted so, they would wait to come to one who left, and never would.
///
/// # Errors
///
/// What is noted of one gone cannot be read, or written.
pub(super) fn note_back_home(
    draft: &mut Draft,
    project: &Project<'_>,
    (place, level): (Option<ZoneId>, AssetUUID),
    ids: &BTreeSet<PersistentId>,
) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let sheet = draft.sheet(key_of(place));
    let erased: HashSet<PersistentId> = sheet.sheet.erased.iter().copied().collect();
    for index in 0..draft.save.away.len() {
        let away = Arc::clone(&draft.save.away[index]);
        if (away.home, away.level) != (place, level) {
            continue;
        }
        let held = away.read(&project.levels)?;
        let components = components_of(&held);
        let parent = |id| named_by(component(components.get(&id)?, PARENT)?);
        let children = children_of(&held.entities, parent);
        let is_back = |id: &PersistentId| !erased.contains(id) && !away.ids.contains(id);
        let noted = held.entities.iter().filter(|id| ids.contains(id));
        let mut next: Vec<PersistentId> = noted.copied().filter(is_back).collect();
        let mut back: HashSet<PersistentId> = next.iter().copied().collect();
        while let Some(one) = next.pop() {
            let under = children.get(&Some(one)).into_iter().flatten().copied();
            next.extend(under.filter(|id| is_back(id) && back.insert(*id)));
        }
        if back.is_empty() {
            continue;
        }
        let left = kept(&held, |id| !back.contains(&id));
        let left = collapse(&left, project.stamps).map_err(|error| error.to_string())?;
        let record = write_scene_file(&left, &CompactEncoding).map_err(|error| error.0)?;
        draft.save.away[index] = Arc::new(Away {
            record,
            ..Away::clone(&away)
        });
    }
    Ok(())
}
