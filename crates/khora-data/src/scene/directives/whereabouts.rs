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

//! Who is where in a save, besides those of each place's level.

use std::collections::{BTreeMap, HashSet};

use khora_core::ecs::{PersistentId, ZoneId};

use super::draft::{key_of, Draft};
use crate::scene::dormant::Hierarchy;
use crate::scene::save::unfolded;
use crate::scene::{SaveRecord, SheetKey, StampSource};

/// Who is in each place of a save besides those of its level.
pub(super) struct Whereabouts {
    pub(super) places: BTreeMap<SheetKey, Made>,
}

impl Whereabouts {
    pub(super) fn of(draft: &Draft, stamps: &dyn StampSource) -> Result<Self, String> {
        let places = draft.keys().into_iter().map(|key| {
            let save = draft.sheet(key);
            let hierarchy = hierarchy_of(&save, stamps)?;
            let drawn = save.sheet.drawn.entities.iter().copied();
            let hung = drawn
                .clone()
                .filter_map(|id| Some((id, hierarchy.parent(id)?)));
            let made = Made {
                hung: hung.collect(),
                made: drawn.chain(hierarchy.parts()).collect(),
            };
            Ok::<_, String>((key, made))
        });
        Ok(Self {
            places: places.collect::<Result<_, _>>()?,
        })
    }

    /// Returns those of every place but `left_out`.
    pub(super) fn but(&self, left_out: &[Option<ZoneId>]) -> HashSet<PersistentId> {
        let is_kept = |key: &SheetKey| !left_out.iter().any(|place| key_of(*place) == *key);
        let kept = self.places.iter().filter(|(key, _)| is_kept(key));
        kept.flat_map(|(_, one)| &one.made).copied().collect()
    }
}

/// Those a sheet makes, or that came from elsewhere.
pub(super) struct Made {
    /// Each of them, the parts of its imprints too.
    pub(super) made: HashSet<PersistentId>,
    /// Those that hang from someone, and whom.
    pub(super) hung: Vec<(PersistentId, PersistentId)>,
}

/// Returns who hangs from whom among those `save` makes, and who is part of which imprint.
///
/// # Errors
///
/// A stamp cannot be read.
pub(super) fn hierarchy_of(
    save: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<Hierarchy, String> {
    let mut hierarchy = Hierarchy::default();
    hierarchy.note_moves(&save.sheet, |_| true);
    hierarchy.note_parents(&save.sheet.drawn);
    let made = hierarchy.note_made(save, stamps);
    made.map_err(|failure| failure.message)?;
    // An imprint does not lay a part taken off it, nor what its stamp hung from that one since.
    let mut whole = save.clone();
    whole
        .imprints
        .retain(|imprint| !stamps.is_left_out(imprint.stamp));
    let roots: HashSet<PersistentId> = whole.imprints.iter().map(|one| one.root).collect();
    let (sheet, _) = unfolded(&whole, stamps).map_err(|failure| failure.message)?;
    let laid: HashSet<PersistentId> = sheet.drawn.entities.iter().copied().collect();
    hierarchy.keep_parts(|id, root| laid.contains(&id) || !roots.contains(&root));
    Ok(hierarchy)
}
