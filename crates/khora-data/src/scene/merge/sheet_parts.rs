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

//! A sheet read by member and component, to be merged with another.

use std::collections::{BTreeSet, HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::value::same_held;
use crate::scene::load::pages::{component, components_of, Components};
use crate::scene::record::{Digest, Record};
use crate::scene::sheet::{LeafPath, Sheet};

/// One value a sheet moves in a component of the stamp.
#[derive(Clone, Copy)]
pub(super) struct Trait<'r> {
    pub(super) path: &'r LeafPath,
    pub(super) below: Digest,
    pub(super) value: &'r Record,
    pub(super) was: Option<&'r Record>,
}

impl Trait<'_> {
    pub(super) fn is(&self, other: &Trait<'_>) -> bool {
        self.path == other.path
            && self.below == other.below
            && same_held(Some(self.value), Some(other.value))
    }

    /// Returns the trait with the former value `other`, the same change, knows of it.
    pub(super) fn knowing(self, other: Option<&Self>) -> Self {
        Self {
            was: self.was.or_else(|| other?.was),
            ..self
        }
    }
}

/// What a sheet does to one component of one member.
pub(super) enum Does<'r> {
    Nothing,
    /// Moves values of the stamp's.
    Moves(&'r [Trait<'r>]),
    /// Puts it on, whole.
    Gives(&'r Record),
    TakesOff,
}

impl Does<'_> {
    pub(super) fn is(&self, other: &Does<'_>) -> bool {
        match (self, other) {
            (Does::Nothing, Does::Nothing) | (Does::TakesOff, Does::TakesOff) => true,
            (Does::Gives(a), Does::Gives(b)) => same_held(Some(a), Some(b)),
            (Does::Moves(a), Does::Moves(b)) => {
                a.len() == b.len() && a.iter().all(|one| b.iter().any(|other| one.is(other)))
            }
            _ => false,
        }
    }
}

/// A sheet over a stamp, by member.
pub(super) struct Parts<'r> {
    pub(super) sheet: &'r Sheet,
    moves: HashMap<PersistentId, HashMap<&'r str, Vec<Trait<'r>>>>,
    given: HashMap<PersistentId, Components<'r>>,
    witnesses: HashMap<PersistentId, Components<'r>>,
    taken: HashMap<PersistentId, HashSet<&'r str>>,
    drawn: HashSet<PersistentId>,
    erased: HashSet<PersistentId>,
}

impl<'r> Parts<'r> {
    pub(super) fn of(sheet: &'r Sheet) -> Self {
        let mut moves: HashMap<PersistentId, HashMap<&str, Vec<Trait<'_>>>> = HashMap::new();
        for column in &sheet.traits {
            let rows = column.rows.iter().zip(&column.below).zip(&column.values);
            for (row, ((id, below), value)) in rows.enumerate() {
                let moved = moves.entry(*id).or_default();
                let moved = moved.entry(&column.component).or_default();
                moved.push(Trait {
                    path: &column.path,
                    below: *below,
                    value,
                    was: column.was.get(row),
                });
            }
        }
        let mut given = components_of(&sheet.added);
        given.extend(components_of(&sheet.drawn));
        let mut taken: HashMap<PersistentId, HashSet<&str>> = HashMap::new();
        for removed in &sheet.removed {
            let names = removed.components.iter().map(String::as_str);
            taken.entry(removed.entity).or_default().extend(names);
        }
        Self {
            sheet,
            moves,
            given,
            witnesses: components_of(&sheet.witnesses),
            taken,
            drawn: sheet.drawn.entities.iter().copied().collect(),
            erased: sheet.erased.iter().copied().collect(),
        }
    }

    /// Returns what the sheet does to the component `name` of the member `id`.
    pub(super) fn does(&self, id: PersistentId, name: &str) -> Does<'_> {
        if let Some(value) = self.given.get(&id).and_then(|held| component(held, name)) {
            return Does::Gives(value);
        }
        if self
            .taken
            .get(&id)
            .is_some_and(|names| names.contains(name))
        {
            return Does::TakesOff;
        }
        match self.moves.get(&id).and_then(|moves| moves.get(name)) {
            Some(moves) => Does::Moves(moves),
            None => Does::Nothing,
        }
    }

    /// Returns the checked component `name` of `id` as the sheet leaves it, when it moves it.
    pub(super) fn witness(&self, id: PersistentId, name: &str) -> Option<&'r Record> {
        component(self.witnesses.get(&id)?, name).map(|it| &**it)
    }

    /// Returns the first member the sheet gives the component `name` to, or moves it in.
    pub(super) fn holder(&self, name: &str) -> Option<PersistentId> {
        let given = self.given.iter();
        let given = given.filter(|(_, held)| component(held, name).is_some());
        let moved = self.moves.iter();
        let moved = moved.filter(|(_, moves)| moves.contains_key(name));
        let given = given.map(|(id, _)| *id);
        given.chain(moved.map(|(id, _)| *id)).min()
    }

    pub(super) fn draws(&self, id: PersistentId) -> bool {
        self.drawn.contains(&id)
    }

    pub(super) fn erases(&self, id: PersistentId) -> bool {
        self.erased.contains(&id)
    }

    /// Adds to `members` every member the sheet speaks of.
    pub(super) fn members(&self, members: &mut BTreeSet<PersistentId>) {
        members.extend(self.moves.keys().chain(self.taken.keys()));
        members.extend(self.given.keys().chain(&self.drawn).chain(&self.erased));
    }

    /// Adds to `names` every component of `id` the sheet speaks of.
    pub(super) fn names<'p>(&'p self, id: PersistentId, names: &mut BTreeSet<&'p str>) {
        let given = self.given.get(&id).into_iter().flatten();
        names.extend(given.map(|(name, _)| *name));
        names.extend(self.moves.get(&id).into_iter().flat_map(HashMap::keys));
        names.extend(self.taken.get(&id).into_iter().flatten());
    }

    /// Returns whether the sheet and `other` do the same to every member, order aside.
    pub(super) fn does_as(&self, other: &Parts<'_>) -> bool {
        let mut members = BTreeSet::new();
        self.members(&mut members);
        other.members(&mut members);
        self.erased == other.erased && !members.into_iter().any(|id| self.differs(other, id))
    }

    /// Returns whether the sheet and `other` do not do the same to the member `id`.
    pub(super) fn differs(&self, other: &Parts<'_>, id: PersistentId) -> bool {
        let mut names = BTreeSet::new();
        self.names(id, &mut names);
        other.names(id, &mut names);
        self.draws(id) != other.draws(id)
            || names
                .into_iter()
                .any(|name| !self.does(id, name).is(&other.does(id, name)))
    }
}
