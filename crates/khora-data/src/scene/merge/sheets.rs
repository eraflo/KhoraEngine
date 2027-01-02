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

//! Two sheets over one stamp merged, without the stamp.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use khora_core::ecs::PersistentId;

use super::order::merge_orders;
use super::sheet_parts::{Does, Parts, Trait};
use super::value::{merge_held, moved_onto, overlap, settle};
use super::MergeConflictKind;
use crate::scene::component_registration::registration_named;
use crate::scene::declared::{described, DeclaredRecord};
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::Pages;
use crate::scene::record::{same, Digest, Record};
use crate::scene::scene_record::SceneRecord;
use crate::scene::sheet::{
    is_broken, leaf_mut, LeafPath, RemovedComponents, Rules, Sheet, TraitColumn, PARENT,
};

/// What two sheets disagreed on: the member, its component if one, where, and what happened.
pub(super) type SheetSaid = Vec<(PersistentId, Option<String>, LeafPath, MergeConflictKind)>;

/// Merges `ours` and `theirs`, two sheets over one stamp, from the sheet `base` they come from.
///
/// `declared` are the merged declarations of the components scripts declare.
pub(super) fn merge_sheets(
    base: &Sheet,
    ours: &Sheet,
    theirs: &Sheet,
    declared: &[DeclaredRecord],
) -> (Sheet, SheetSaid) {
    let (base, ours, theirs) = (Parts::of(base), Parts::of(ours), Parts::of(theirs));
    let mut members = BTreeSet::new();
    for side in [&base, &ours, &theirs] {
        side.members(&mut members);
    }
    let has = |side: &Parts<'_>, id| match base.draws(id) || ours.draws(id) || theirs.draws(id) {
        true => side.draws(id),
        false => !side.erases(id),
    };

    let mut merged = Merged {
        declared,
        ..Merged::default()
    };
    for id in &members {
        let id = *id;
        let was = has(&base, id);
        match (has(&ours, id), has(&theirs, id)) {
            (true, true) => merged.merge(id, &base, &ours, &theirs),
            // Alone: which members were erased together only the stamp tells.
            (true, false) if !was || ours.differs(&base, id) => {
                merged.take(id, &ours);
                if was {
                    merged.erased_by(id, MergeConflictKind::ErasedByTheirs);
                }
            }
            (false, true) if !was || theirs.differs(&base, id) => {
                merged.take(id, &theirs);
                if was {
                    merged.erased_by(id, MergeConflictKind::ErasedByOurs);
                }
            }
            _ if ours.erases(id) || theirs.erases(id) => merged.erased.push(id),
            _ => {}
        }
    }
    merged.finish(&base, &ours, &theirs)
}

/// The parts of the merged sheet, member by member.
#[derive(Default)]
struct Merged<'d> {
    /// How the components scripts declare are declared, merged.
    declared: &'d [DeclaredRecord],
    /// By component, place, and whether the former value is known.
    traits: BTreeMap<(String, String, bool), TraitColumn>,
    drawn: HashMap<PersistentId, OwnedComponents>,
    added: BTreeMap<PersistentId, OwnedComponents>,
    witnesses: BTreeMap<PersistentId, OwnedComponents>,
    removed: BTreeMap<PersistentId, Vec<String>>,
    erased: Vec<PersistentId>,
    said: SheetSaid,
}

impl Merged<'_> {
    fn erased_by(&mut self, id: PersistentId, kind: MergeConflictKind) {
        self.said.push((id, None, LeafPath::default(), kind));
    }

    /// Takes the member `id` as `side` has it.
    fn take(&mut self, id: PersistentId, side: &Parts<'_>) {
        if side.draws(id) {
            self.drawn.entry(id).or_default();
        }
        let mut names = BTreeSet::new();
        side.names(id, &mut names);
        for name in names {
            self.put(id, name, &side.does(id, name), side.witness(id, name));
        }
    }

    fn put(&mut self, id: PersistentId, name: &str, does: &Does<'_>, witness: Option<&Record>) {
        match does {
            Does::Nothing => {}
            Does::TakesOff => self.removed.entry(id).or_default().push(name.to_owned()),
            Does::Gives(value) => {
                let given = (name.to_owned(), (*value).clone().into());
                match self.drawn.get_mut(&id) {
                    Some(drawn) => drawn.push(given),
                    None => self.added.entry(id).or_default().push(given),
                }
            }
            Does::Moves(moves) => {
                for moved in *moves {
                    self.put_trait(id, name, moved);
                }
                if let Some(witness) = witness {
                    let witnesses = self.witnesses.entry(id).or_default();
                    witnesses.push((name.to_owned(), witness.clone().into()));
                }
            }
        }
    }

    fn put_trait(&mut self, id: PersistentId, name: &str, moved: &Trait<'_>) {
        let key = (name.to_owned(), moved.path.to_string(), moved.was.is_some());
        let column = self.traits.entry(key).or_insert_with(|| TraitColumn {
            component: name.to_owned(),
            path: moved.path.clone(),
            ..TraitColumn::default()
        });
        column.rows.push(id);
        column.below.push(moved.below);
        column.values.push(moved.value.clone());
        column.was.extend(moved.was.cloned());
    }

    /// Merges the member `id`, which both sides have.
    fn merge(&mut self, id: PersistentId, base: &Parts<'_>, ours: &Parts<'_>, theirs: &Parts<'_>) {
        if ours.draws(id) || theirs.draws(id) {
            self.drawn.entry(id).or_default();
        }
        let mut names = BTreeSet::new();
        for side in [base, ours, theirs] {
            side.names(id, &mut names);
        }
        for name in names {
            let (was, our, their) = (
                base.does(id, name),
                ours.does(id, name),
                theirs.does(id, name),
            );
            let witnesses = [ours.witness(id, name), theirs.witness(id, name)];
            if our.is(&their) {
                let witness = first_of(witnesses).map(|(_, witness)| witness);
                match (&our, &their) {
                    (Does::Moves(here), Does::Moves(there)) => {
                        let moves: Vec<Trait<'_>> = here
                            .iter()
                            .map(|moved| moved.knowing(at(there, moved.path)))
                            .collect();
                        self.put(id, name, &Does::Moves(&moves), witness);
                    }
                    _ => self.put(id, name, &our, witness),
                }
                continue;
            }
            if was.is(&their) {
                self.put(id, name, &our, witnesses[0].or(witnesses[1]));
                continue;
            }
            if was.is(&our) {
                self.put(id, name, &their, witnesses[1].or(witnesses[0]));
                continue;
            }
            let mut said = Vec::new();
            match (
                held(&was),
                held(&our),
                held(&their),
                moved(&our),
                moved(&their),
            ) {
                (_, _, _, Some(our), Some(their)) => {
                    let was = moved(&was).unwrap_or_default();
                    said = self.merge_moves(id, name, [was, our, their], witnesses);
                }
                (Some(was), Some(our), Some(their), ..) => {
                    let (merged, conflicts) = merge_held(name, [was, our, their], self.declared);
                    if let Some(merged) = &merged {
                        self.put(id, name, &Does::Gives(merged), None);
                    }
                    said = conflicts;
                }
                _ => {
                    let (kept, witness, kind) = match (&our, &their) {
                        (Does::TakesOff, _) if name != PARENT => {
                            (&their, witnesses[1], MergeConflictKind::TakenOffByOurs)
                        }
                        (_, Does::TakesOff) if name != PARENT => {
                            (&our, witnesses[0], MergeConflictKind::TakenOffByTheirs)
                        }
                        _ => (&our, witnesses[0], MergeConflictKind::BothChanged),
                    };
                    self.put(id, name, kept, witness);
                    said.push((LeafPath::default(), kind));
                }
            }
            let said = said.into_iter();
            self.said
                .extend(said.map(|(path, kind)| (id, Some(name.to_owned()), path, kind)));
        }
    }

    /// Merges the values two sheets move in one component, and returns what they disagreed on.
    fn merge_moves(
        &mut self,
        id: PersistentId,
        name: &str,
        [was, our, their]: [&[Trait<'_>]; 3],
        witnesses: [Option<&Record>; 2],
    ) -> Vec<(LeafPath, MergeConflictKind)> {
        let registration = registration_named(name);
        let rules = Rules::of(name, self.declared);
        let changed = |side: &[Trait<'_>], path: &LeafPath| match (at(was, path), at(side, path)) {
            (Some(was), Some(now)) => !was.is(now),
            (None, None) => false,
            _ => true,
        };
        let mut paths: Vec<&LeafPath> = Vec::new();
        for moved in was.iter().chain(our).chain(their) {
            if !paths.contains(&moved.path) {
                paths.push(moved.path);
            }
        }
        // One of the two changed the shape the other moved a value in.
        let crossed = |side: &[Trait<'_>], path: &LeafPath| {
            let mut others = paths.iter();
            let other = others
                .find(|other| ***other != *path && overlap(other, path) && changed(side, other));
            other.map(|other| {
                if other.0.len() < path.0.len() {
                    *other
                } else {
                    path
                }
                .clone()
            })
        };

        let mut said: Vec<(LeafPath, MergeConflictKind)> = Vec::new();
        let mut computed: Vec<(Trait<'_>, Record)> = Vec::new();
        for path in &paths {
            let (was, here, there) = (at(was, path), at(our, path), at(their, path));
            let (by_ours, by_theirs) = (changed(our, path), changed(their, path));
            let conflict = if by_ours {
                crossed(their, path)
            } else {
                crossed(our, path).filter(|_| by_theirs)
            };
            if let Some(place) = conflict {
                said.push((place, MergeConflictKind::BothChanged));
                computed.extend(here.map(|here| (*here, here.value.clone())));
                continue;
            }
            let kept = match (here, there) {
                (Some(here), there) if !by_ours && !by_theirs => {
                    let kept = here.knowing(there);
                    computed.push((kept, kept.value.clone()));
                    continue;
                }
                _ if !by_theirs => here,
                _ if !by_ours => there,
                (Some(here), Some(there)) => {
                    // Of two stamps read, one: whichever, the same whoever merges.
                    let onto = if here.below >= there.below {
                        here
                    } else {
                        there
                    };
                    let other = (here.below == there.below).then_some(there);
                    let former = match was {
                        Some(was) => moved_onto(rules, was, onto),
                        None if here.below == there.below => here.was.or(there.was).cloned(),
                        None => onto.was.cloned(),
                    };
                    let sides = moved_onto(rules, here, onto).zip(moved_onto(rules, there, onto));
                    let settled = sides
                        .map(|(our, their)| settle(rules, path, former.as_ref(), &our, &their));
                    let (from, value) = match settled {
                        Some((value, is_settled)) => {
                            if !is_settled {
                                said.push(((*path).clone(), MergeConflictKind::BothChanged));
                            }
                            (onto.knowing(other), value)
                        }
                        None => {
                            said.push(((*path).clone(), MergeConflictKind::BothChanged));
                            (*here, here.value.clone())
                        }
                    };
                    computed.push((from, value));
                    continue;
                }
                (None, None) => None,
                _ => {
                    said.push(((*path).clone(), MergeConflictKind::BothChanged));
                    here
                }
            };
            computed.extend(kept.map(|kept| (*kept, kept.value.clone())));
        }
        let places: Vec<LeafPath> = said.iter().map(|(path, _)| path.clone()).collect();
        let is_inside = |path: &LeafPath, place: &LeafPath| path != place && overlap(path, place);
        said.retain(|(path, _)| {
            let mut above = places.iter().filter(|place| place.0.len() < path.0.len());
            !above.any(|place| is_inside(path, place))
        });
        said.sort_by_cached_key(|(path, _)| path.to_string());
        said.dedup();

        let witness = witness_of(&computed, [our, their], witnesses);
        let is_refused = witness.as_ref().is_some_and(|merged| {
            let sides = witnesses[0].zip(witnesses[1]).zip(registration);
            sides.is_some_and(|((our, their), registration)| {
                !same(merged, our) && is_broken(registration, merged, [our, their])
            })
        });
        if is_refused {
            self.put(id, name, &Does::Moves(our), witnesses[0]);
            return vec![(LeafPath::default(), MergeConflictKind::Refused)];
        }
        let moves: Vec<Trait<'_>> = computed
            .iter()
            .map(|(from, value)| Trait { value, ..*from })
            .collect();
        if !moves.is_empty() {
            self.put(id, name, &Does::Moves(&moves), witness.as_ref());
        }
        said
    }

    fn finish(self, base: &Parts<'_>, ours: &Parts<'_>, theirs: &Parts<'_>) -> (Sheet, SheetSaid) {
        let declared = self.declared;
        let part = |held: Vec<(PersistentId, OwnedComponents)>| {
            let mut pages = Pages::default();
            let mut entities = Vec::with_capacity(held.len());
            for (id, components) in held {
                entities.push(id);
                pages.push(id, components);
            }
            SceneRecord {
                entities,
                imprints: Vec::new(),
                declared: described(&pages.pages, declared),
                pages: pages.pages,
            }
        };
        // The members made keep one side's order, then the other's, whoever merges.
        let (one, other) = (&ours.sheet.drawn.entities, &theirs.sheet.drawn.entities);
        let (first, second) = if one <= other {
            (one, other)
        } else {
            (other, one)
        };
        let mut held = self.drawn;
        let drawn = first.iter().chain(second);
        let drawn = drawn
            .filter_map(|id| Some((*id, held.remove(id)?)))
            .collect();

        let traits: Vec<TraitColumn> = self.traits.into_values().collect();
        let is_moved = |name: &str| traits.iter().any(|column| column.component == name);
        let redeclared = super::declarations::merge_named(
            &base.sheet.redeclared,
            &ours.sheet.redeclared,
            &theirs.sheet.redeclared,
            |redeclared| &redeclared.component,
            |redeclared| redeclared.below,
        );
        let is_redeclared = |name: &str| {
            redeclared
                .iter()
                .any(|redeclared| redeclared.component == name)
        };
        let of_sheets = ours.sheet.declared.iter().chain(&theirs.sheet.declared);
        let of_sheets: BTreeSet<&str> = of_sheets.map(|one| one.name.as_str()).collect();
        let named = declared.iter().filter(|declared| {
            let name = declared.name.as_str();
            of_sheets.contains(name) && (is_moved(name) || is_redeclared(name))
        });
        let removed = self.removed.into_iter();
        let sheet = Sheet {
            drawn: part(drawn),
            added: part(self.added.into_iter().collect()),
            witnesses: part(self.witnesses.into_iter().collect()),
            removed: removed
                .map(|(entity, components)| RemovedComponents { entity, components })
                .collect(),
            erased: self.erased,
            orders: merge_orders(&base.sheet.orders, &ours.sheet.orders, &theirs.sheet.orders),
            declared: named.cloned().collect(),
            redeclared,
            traits,
        };
        (sheet, self.said)
    }
}

/// Returns the component a sheet leaves, when it gives one or leaves the stamp alone.
fn held<'r>(does: &Does<'r>) -> Option<Option<&'r Record>> {
    match does {
        Does::Nothing => Some(None),
        Does::Gives(value) => Some(Some(value)),
        _ => None,
    }
}

/// Returns the values a sheet moves in the stamp's component, none when it leaves it alone.
fn moved<'r>(does: &Does<'r>) -> Option<&'r [Trait<'r>]> {
    match does {
        Does::Nothing => Some(&[]),
        Does::Moves(moves) => Some(moves),
        _ => None,
    }
}

fn at<'m, 'r>(moves: &'m [Trait<'r>], path: &LeafPath) -> Option<&'m Trait<'r>> {
    moves.iter().find(|moved| moved.path == path)
}

/// Returns the witness a merge starts from, with the side it is of: the same whoever merges.
///
/// Two may hold other values where no side moved any: their sheets read two stamps.
fn first_of(witnesses: [Option<&Record>; 2]) -> Option<(usize, &Record)> {
    match witnesses {
        [Some(ours), Some(theirs)] if Digest::of(theirs) < Digest::of(ours) => Some((1, theirs)),
        [Some(ours), _] => Some((0, ours)),
        [None, theirs] => Some((1, theirs?)),
    }
}

/// Returns the checked component the merged `moves` leave: a side's own, the other's values in it.
fn witness_of(
    moves: &[(Trait<'_>, Record)],
    sides: [&[Trait<'_>]; 2],
    witnesses: [Option<&Record>; 2],
) -> Option<Record> {
    let (index, own) = first_of(witnesses)?;
    let mut witness = own.clone();
    // A value this side moved and the merge does not: as the other side has it.
    let mut other = witnesses[1 - index].cloned();
    for moved in sides[index] {
        if moves.iter().any(|(kept, _)| kept.path == moved.path) {
            continue;
        }
        let stamps = other.as_mut().and_then(|other| leaf_mut(other, moved.path));
        if let (Some(leaf), Some(stamps)) = (leaf_mut(&mut witness, moved.path), stamps) {
            *leaf = stamps.clone();
        }
    }
    for (kept, value) in moves {
        if let Some(leaf) = leaf_mut(&mut witness, kept.path) {
            *leaf = value.clone();
        }
    }
    Some(witness)
}
