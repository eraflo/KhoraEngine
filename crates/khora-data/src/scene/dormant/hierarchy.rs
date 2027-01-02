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

//! Who hangs from what is missing, at any depth.

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::Needs;
use crate::scene::load::pages::{component, components_of};
use crate::scene::scene_record::ImprintRecord;
use crate::scene::sheet::{named_by, Sheet, PARENT};
use crate::scene::stamp::{lacking, members_of};
use crate::scene::{LoadFailure, Outline, SaveRecord, SceneRecord, StampSource};

/// Who hangs from whom, and who is part of which imprint.
#[derive(Default)]
pub(in crate::scene) struct Hierarchy {
    parents: HashMap<PersistentId, PersistentId>,
    /// The root of the imprint each member is part of: it is there with it, or not at all.
    roots: HashMap<PersistentId, PersistentId>,
    /// What each imprint that cannot be laid needs, by its root.
    lacking: HashMap<PersistentId, Needs>,
}

impl Hierarchy {
    /// Notes the imprints of `save`: their parts, or what they need when it is missing from
    /// `stamps`, and those of their parts it tells of.
    ///
    /// # Errors
    ///
    /// A stamp the game does not go without cannot be read.
    pub(in crate::scene) fn note_made(
        &mut self,
        save: &SaveRecord,
        stamps: &dyn StampSource,
    ) -> Result<(), LoadFailure> {
        for Outline { root, bearers, .. } in &save.outlines {
            self.roots.extend(bearers.iter().map(|id| (*id, *root)));
        }
        self.note_imprints(&save.imprints, stamps)
    }

    /// Notes `imprints`: their parts, or what they need when it is missing from `stamps`.
    ///
    /// # Errors
    ///
    /// A stamp the game does not go without cannot be read.
    pub(in crate::scene) fn note_imprints(
        &mut self,
        imprints: &[ImprintRecord],
        stamps: &dyn StampSource,
    ) -> Result<(), LoadFailure> {
        for ImprintRecord { root, stamp, sheet } in imprints {
            self.note_moves(sheet, |id| id == *root);
            if stamps.is_left_out(*stamp) {
                self.lacking.insert(*root, lacking(*stamp, stamps));
                continue;
            }
            let members = members_of(*stamp, *root, stamps)?.into_iter();
            let members = members.filter(|id| id != root);
            self.roots.extend(members.map(|id| (id, *root)));
        }
        Ok(())
    }

    /// Notes whom each entity of `record` hangs from.
    pub(in crate::scene) fn note_parents(&mut self, record: &SceneRecord) {
        for (id, components) in components_of(record) {
            let parent = component(&components, PARENT).and_then(|it| named_by(it));
            self.parents.extend(parent.map(|parent| (id, parent)));
        }
    }

    /// Notes whom `sheet` hangs those `is_told` accepts from, in the place of what was noted.
    pub(in crate::scene) fn note_moves(
        &mut self,
        sheet: &Sheet,
        is_told: impl Fn(PersistentId) -> bool,
    ) {
        let mut hang = |id: PersistentId, parent: Option<PersistentId>| {
            if is_told(id) {
                match parent {
                    Some(parent) => self.parents.insert(id, parent),
                    None => self.parents.remove(&id),
                };
            }
        };
        for removed in &sheet.removed {
            if removed.components.iter().any(|name| name == PARENT) {
                hang(removed.entity, None);
            }
        }
        for column in &sheet.traits {
            if column.component == PARENT {
                let moved = column.rows.iter().zip(&column.values);
                moved.for_each(|(id, parent)| hang(*id, named_by(parent)));
            }
        }
        for (id, components) in components_of(&sheet.added) {
            if let Some(parent) = component(&components, PARENT) {
                hang(id, named_by(parent));
            }
        }
    }

    /// Returns what each imprint that cannot be laid needs, by its root.
    pub(in crate::scene) fn lacking(&self) -> &HashMap<PersistentId, Needs> {
        &self.lacking
    }

    /// Returns every stamp its imprints need that is missing.
    pub(in crate::scene) fn needs(&self) -> Needs {
        self.lacking.values().flatten().copied().collect()
    }

    /// Returns whom `id` hangs from.
    pub(in crate::scene) fn parent(&self, id: PersistentId) -> Option<PersistentId> {
        self.parents.get(&id).copied()
    }

    /// Returns every part of the imprints noted but their roots.
    pub(in crate::scene) fn parts(&self) -> impl Iterator<Item = PersistentId> + '_ {
        self.roots.keys().copied()
    }

    /// Has no imprint lay the parts `is_laid` refuses, each given with the root of its own.
    pub(in crate::scene) fn keep_parts(
        &mut self,
        is_laid: impl Fn(PersistentId, PersistentId) -> bool,
    ) {
        self.roots.retain(|id, root| is_laid(*id, *root));
    }

    /// Returns the root of the imprint `id` is laid by; `None` for one no imprint lays.
    pub(in crate::scene) fn root_of(&self, id: PersistentId) -> Option<PersistentId> {
        self.roots.get(&id).copied()
    }

    /// Returns those of `entities` that are among `marked`, or hang from one that is, each with
    /// what is needed.
    ///
    /// One that hangs from someone who is not `there` needs `unknown`; one that needs nothing is
    /// left out.
    pub(in crate::scene) fn beneath(
        &self,
        entities: &[PersistentId],
        there: &HashSet<PersistentId>,
        marked: &HashMap<PersistentId, Needs>,
        unknown: &Needs,
    ) -> HashMap<PersistentId, Needs> {
        let mut settled: HashMap<PersistentId, Needs> = HashMap::new();
        for id in entities {
            let mut path = Vec::new();
            let mut at = Some(*id);
            let needs = loop {
                let Some(one) = at else { break Needs::new() };
                if let Some(known) = settled.get(&one) {
                    break known.clone();
                }
                if let Some(needs) = marked.get(&one) {
                    break needs.clone();
                }
                if !there.contains(&one) {
                    let Some(root) = self.roots.get(&one) else {
                        break unknown.clone();
                    };
                    at = Some(*root);
                    continue;
                }
                path.push(one);
                // Until the walk ends: a loop of parents comes back here, and stops.
                settled.insert(one, Needs::new());
                at = self.parent(one);
            };
            settled.insert(*id, needs.clone());
            settled.extend(path.into_iter().map(|one| (one, needs.clone())));
        }
        let needing = entities.iter().filter_map(|id| {
            let needs = settled.remove(id)?;
            (!needs.is_empty()).then_some((*id, needs))
        });
        needing.collect()
    }
}

/// Returns why an entity that needs `needs` is not there.
pub(in crate::scene) fn why(needs: &Needs) -> String {
    let needs: Vec<String> = needs.iter().map(AssetUUID::to_string).collect();
    format!("the game goes without the stamp {}", needs.join(", "))
}
