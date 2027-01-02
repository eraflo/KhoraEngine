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

//! [`Outline`], what a save tells of an imprint to a game that lacks its stamp.

use std::collections::{BTreeSet, HashMap, HashSet};

use khora_core::ecs::PersistentId;
use serde::{Deserialize, Serialize};

use crate::scene::load::pages::{component, components_of};
use crate::scene::scene_record::ImprintRecord;
use crate::scene::sheet::{named_by, Sheet, PARENT};
use crate::scene::stamp::{tied_to, MEMBER};
use crate::scene::zone::{traveller_in, TRAVELLER};

/// What only its stamp says of an imprint, and a game without that stamp must know.
///
/// See the book: concepts/saves.md, "When a mod is gone".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outline {
    /// The root of the imprint.
    pub root: PersistentId,
    /// Its parts that something not of it hangs from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bearers: Vec<PersistentId>,
    /// The name it travels under, empty for one without; `None` when it is no traveller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traveller: Option<String>,
}

/// Returns the outline of each of `imprints` that has one, `sheet` drawing them in full.
pub(super) fn outlines(sheet: &Sheet, imprints: &[ImprintRecord]) -> Vec<Outline> {
    if imprints.is_empty() {
        return Vec::new();
    }
    let held = components_of(&sheet.drawn);
    let roots: HashSet<PersistentId> = imprints.iter().map(|imprint| imprint.root).collect();
    let above = |id: &PersistentId| tied_to(component(held.get(id)?, MEMBER)?);
    // The outermost imprint `id` is part of, however many are nested in it.
    let imprint_of = |id: PersistentId| {
        let mut ties = std::iter::successors(Some(id), above).take(held.len() + 1);
        ties.find(|id| roots.contains(id))
    };
    let parent = |held| named_by(component(held, PARENT)?);
    let made = held.iter();
    let made = made.filter_map(|(id, held)| Some((*id, parent(held)?)));
    let mut bearers: HashMap<PersistentId, BTreeSet<PersistentId>> = HashMap::new();
    for (id, bearer) in made.chain(sheet.parents()) {
        let Some(root) = imprint_of(bearer).filter(|root| *root != bearer) else {
            continue;
        };
        if imprint_of(id) != Some(root) {
            bearers.entry(root).or_default().insert(bearer);
        }
    }
    let outlines = imprints.iter().map(|imprint| {
        let root = imprint.root;
        let traveller = held.get(&root).and_then(|held| component(held, TRAVELLER));
        let traveller = traveller.and_then(|it| traveller_in(it));
        let bearers = bearers.remove(&root).unwrap_or_default();
        Outline {
            root,
            bearers: bearers.into_iter().collect(),
            traveller: traveller.map(|traveller| traveller.name),
        }
    });
    let is_told = |one: &Outline| !one.bearers.is_empty() || one.traveller.is_some();
    outlines.filter(is_told).collect()
}
