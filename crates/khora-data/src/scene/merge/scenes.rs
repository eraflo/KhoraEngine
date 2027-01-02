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

//! Three records read as this build reads them, merged entity by entity.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::declarations::ApartField;
use super::fate::{fates, Whose};
use super::order::ordered;
use super::sheet_parts::Parts;
use super::sheets::merge_sheets;
use super::side::{parent_of, Body, Side};
use super::unfit::Unfit;
use super::value::{merge_held, same_held};
use super::{MergeConflict, MergeConflictKind, SceneMerge};
use crate::scene::declared::{described, DeclaredRecord};
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::{component, components_of, owned, Components, Pages};
use crate::scene::record::Record;
use crate::scene::record::SharedRecord;
use crate::scene::scene_record::{ImprintRecord, SceneRecord};
use crate::scene::sheet::{bare, named_by, undo_loops, LeafPath, Sheet, PARENT};
use crate::scene::stamp::LINK;

/// The component naming an entity.
const NAME: &str = "Name";

/// Merges `ours` and `theirs` from `base`, three records read under `declared`.
///
/// `declared_apart` are the fields of script components the two sides declared apart,
/// `unfit` the values reading a side lost.
pub(super) fn merge(
    [base, ours, theirs]: [&SceneRecord; 3],
    declared: &[DeclaredRecord],
    declared_apart: &[ApartField],
    unfit: Vec<Unfit>,
) -> SceneMerge {
    let (base, ours, theirs) = (Side::of(base), Side::of(ours), Side::of(theirs));
    let (fates, erased) = fates(&base, &ours, &theirs);
    let mut merging = Merging {
        declared,
        plain: HashMap::new(),
        imprints: HashMap::new(),
        said: Vec::new(),
    };
    for (id, kind) in erased {
        merging.say(id, id, None, String::new(), kind);
    }
    let mut ids: Vec<&PersistentId> = fates.keys().collect();
    ids.sort();
    for id in ids {
        match (fates[id], ours.body(*id), theirs.body(*id)) {
            (Whose::Both, Some(our), Some(their)) => {
                merging.merge(*id, base.body(*id), our, their);
            }
            (_, Some(body), None) | (_, None, Some(body)) => merging.take(*id, body),
            _ => {}
        }
    }

    let mut parents: HashMap<PersistentId, Option<PersistentId>> =
        fates.keys().map(|id| (*id, merging.parent(*id))).collect();
    merging.undo_loops(&base, &ours, &theirs, &mut parents);
    let entities = ordered(&base, &ours, &theirs, &parents);
    merging.say_declared_apart(&entities, declared_apart);
    merging.say_unfit(unfit);
    merging.finish(entities)
}

/// Something two sides disagreed on, under the scene's entity it is listed at.
type Said = (PersistentId, MergeConflict);

/// The merged scene being made.
struct Merging<'d> {
    declared: &'d [DeclaredRecord],
    plain: HashMap<PersistentId, OwnedComponents>,
    imprints: HashMap<PersistentId, ImprintRecord>,
    said: Vec<Said>,
}

impl Merging<'_> {
    fn say(
        &mut self,
        under: PersistentId,
        entity: PersistentId,
        component: Option<String>,
        path: String,
        kind: MergeConflictKind,
    ) {
        let conflict = MergeConflict {
            entity,
            name: None,
            component,
            path,
            kind,
        };
        self.said.push((under, conflict));
    }

    fn take(&mut self, id: PersistentId, body: Body<'_>) {
        match body {
            Body::Plain(components) => {
                self.plain.insert(id, owned(components));
            }
            Body::Imprint(imprint) => {
                self.imprints.insert(id, imprint.clone());
            }
        }
    }

    /// Merges the entity `id`, which both sides have.
    fn merge(&mut self, id: PersistentId, was: Option<Body<'_>>, our: Body<'_>, their: Body<'_>) {
        if our.is(their) {
            return self.take(id, our.or_as_written(their, was));
        }
        if was.is_some_and(|was| was.is(their)) {
            return self.take(id, our);
        }
        if was.is_some_and(|was| was.is(our)) {
            return self.take(id, their);
        }
        match (our, their) {
            (Body::Plain(our), Body::Plain(their)) => {
                let was = match was {
                    Some(Body::Plain(was)) => Some(was),
                    _ => None,
                };
                self.merge_components(id, was, our, their);
            }
            (Body::Imprint(our), Body::Imprint(their)) => {
                let nothing = Sheet::default();
                let (linked, was) = match was {
                    Some(Body::Imprint(was)) => (Some(was.stamp), &was.sheet),
                    _ => (None, &nothing),
                };
                let stamp = if our.stamp == their.stamp || linked == Some(their.stamp) {
                    our.stamp
                } else if linked == Some(our.stamp) {
                    their.stamp
                } else {
                    return self.keep_our_link(id, Body::Imprint(our));
                };
                let (sheet, said) = merge_sheets(was, &our.sheet, &their.sheet, self.declared);
                for (member, component, path, kind) in said {
                    self.say(id, member, component, path.to_string(), kind);
                }
                self.imprints.insert(
                    id,
                    ImprintRecord {
                        root: id,
                        stamp,
                        sheet,
                    },
                );
            }
            _ => self.keep_our_link(id, our),
        }
    }

    /// Takes `our` body of an entity the two sides link apart.
    fn keep_our_link(&mut self, id: PersistentId, our: Body<'_>) {
        self.take(id, our);
        let link = Some(LINK.to_owned());
        self.say(id, id, link, String::new(), MergeConflictKind::BothChanged);
    }

    /// Says each field declared apart, on the first of `entities` that holds its component.
    fn say_declared_apart(&mut self, entities: &[PersistentId], apart: &[ApartField]) {
        for ApartField {
            component, name, ..
        } in apart
        {
            let holder = entities.iter().find_map(|id| {
                if let Some(imprint) = self.imprints.get(id) {
                    let member = Parts::of(&imprint.sheet).holder(component)?;
                    return Some((*id, member));
                }
                let mut held = self.plain.get(id)?.iter();
                held.any(|(held, _)| held == component)
                    .then_some((*id, *id))
            });
            if let Some((under, entity)) = holder {
                let kind = MergeConflictKind::BothChanged;
                self.say(under, entity, Some(component.clone()), name.clone(), kind);
            }
        }
    }

    /// Says each value a side lost to the type its field now has, on an entity still there.
    fn say_unfit(&mut self, unfit: Vec<Unfit>) {
        for lost in unfit {
            let is_there =
                self.plain.contains_key(&lost.under) || self.imprints.contains_key(&lost.under);
            let is_said = self.said.iter().any(|(_, said)| {
                said.entity == lost.entity
                    && said.component.as_ref() == Some(&lost.component)
                    && said.path == lost.path
            });
            if is_there && !is_said {
                let (component, kind) = (Some(lost.component), MergeConflictKind::Unfit);
                self.say(lost.under, lost.entity, component, lost.path, kind);
            }
        }
    }

    fn merge_components(
        &mut self,
        id: PersistentId,
        was: Option<&Components<'_>>,
        our: &Components<'_>,
        their: &Components<'_>,
    ) {
        let mut names: Vec<&str> = our.iter().chain(their).map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        let mut components = Vec::with_capacity(names.len());
        for name in names {
            let held = |side: &Components<'_>| component(side, name).cloned();
            let (former, our, their) = (was.and_then(held), held(our), held(their));
            // Both placed an entity the base does not list: a root is a place as well.
            let is_placed_apart = name == PARENT && was.is_none();
            let (merged, said) = if is_placed_apart && !same_held(our.as_deref(), their.as_deref())
            {
                let apart = (LeafPath::default(), MergeConflictKind::BothChanged);
                (our.map(SharedRecord::into_record), vec![apart])
            } else {
                let sides = [former.as_deref(), our.as_deref(), their.as_deref()];
                merge_held(name, sides, self.declared)
            };
            components.extend(merged.map(|merged| (name.to_owned(), merged.into())));
            for (path, kind) in said {
                self.say(id, id, Some(name.to_owned()), path.to_string(), kind);
            }
        }
        self.plain.insert(id, components);
    }

    /// Returns what the merged entity `id` hangs from.
    fn parent(&self, id: PersistentId) -> Option<PersistentId> {
        if let Some(imprint) = self.imprints.get(&id) {
            return parent_of(imprint);
        }
        let mut held = self.plain.get(&id)?.iter();
        named_by(&held.find(|(name, _)| name == PARENT)?.1)
    }

    /// Hangs back where the base did each entity theirs moved that closes a loop with ours' moves.
    fn undo_loops(
        &mut self,
        base: &Side<'_>,
        ours: &Side<'_>,
        theirs: &Side<'_>,
        parents: &mut HashMap<PersistentId, Option<PersistentId>>,
    ) {
        let moved_by_theirs = |id: &PersistentId| {
            let (was, our) = (base.parents.get(id), ours.parents.get(id));
            let their = theirs.parents.get(id);
            their != was && their != our && parents[id].as_ref() == their
        };
        let moved: HashSet<PersistentId> =
            parents.keys().copied().filter(moved_by_theirs).collect();
        let mut entities: Vec<PersistentId> = parents.keys().copied().collect();
        entities.sort();
        let mut hung: HashMap<PersistentId, PersistentId> = parents
            .iter()
            .filter_map(|(id, parent)| Some((*id, (*parent)?)))
            .collect();
        // One gone since holds nothing: the entity is a root.
        let is_there = |was: &PersistentId| parents.contains_key(was) || !base.holds(*was);
        let former = moved.iter().filter_map(|id| {
            let was = base.parents.get(id).copied().filter(is_there);
            Some((*id, was?))
        });
        let former: HashMap<PersistentId, PersistentId> = former.collect();
        for id in undo_loops(&entities, &mut hung, moved, |id| former.get(&id).copied()) {
            let was = former.get(&id).and_then(|_| parent_record(base.body(id)?));
            self.hang(id, was);
            self.said
                .retain(|(_, said)| said.entity != id || said.component.as_deref() != Some(PARENT));
            let parent = Some(PARENT.to_owned());
            self.say(id, id, parent, String::new(), MergeConflictKind::Loop);
            parents.insert(id, hung.get(&id).copied());
        }
    }

    /// Hangs the entity `id` from what `parent` names, `None` for a root.
    fn hang(&mut self, id: PersistentId, parent: Option<Record>) {
        let given = parent.map(|parent| (PARENT.to_owned(), parent));
        let Some(imprint) = self.imprints.get_mut(&id) else {
            let held = self.plain.entry(id).or_default();
            held.retain(|(name, _)| name != PARENT);
            held.extend(given.map(|(n, v)| (n, v.into())));
            return;
        };
        let added = &imprint.sheet.added;
        let mut pages = Pages::default();
        let mut entities = added.entities.clone();
        let mut held = components_of(added);
        let mut own = owned(&held.remove(&id).unwrap_or_default());
        own.retain(|(name, _)| name != PARENT);
        own.extend(given.map(|(n, v)| (n, v.into())));
        if !entities.contains(&id) {
            entities.push(id);
        }
        entities.retain(|other| *other != id || !own.is_empty());
        for entity in &entities {
            let components = if *entity == id {
                std::mem::take(&mut own)
            } else {
                held.get(entity).map(owned).unwrap_or_default()
            };
            pages.push(*entity, components);
        }
        imprint.sheet.added = SceneRecord {
            entities,
            declared: described(&pages.pages, &added.declared),
            pages: pages.pages,
            imprints: Vec::new(),
        };
    }

    fn finish(mut self, entities: Vec<PersistentId>) -> SceneMerge {
        let rank: HashMap<PersistentId, usize> = entities
            .iter()
            .enumerate()
            .map(|(rank, id)| (*id, rank))
            .collect();
        self.said
            .sort_by_key(|(under, said)| (rank.get(under).copied(), said.entity != *under));
        let mut conflicts: Vec<MergeConflict> = Vec::with_capacity(self.said.len());
        for (under, conflict) in std::mem::take(&mut self.said) {
            let name = self.name_of(under, conflict.entity);
            conflicts.push(MergeConflict { name, ..conflict });
        }

        let mut pages = Pages::default();
        for id in &entities {
            pages.push(*id, self.plain.remove(id).unwrap_or_default());
        }
        let imprints = entities.iter();
        let imprints = imprints.filter_map(|id| self.imprints.remove(id)).collect();
        let record = SceneRecord {
            imprints,
            declared: described(&pages.pages, self.declared),
            pages: pages.pages,
            entities,
        };
        SceneMerge { record, conflicts }
    }

    /// Returns the name of the merged entity `id`, or of a member as the sheet of its
    /// imprint, rooted at `under`, gives it.
    fn name_of(&self, under: PersistentId, id: PersistentId) -> Option<String> {
        if let Some(held) = self.plain.get(&id) {
            let (_, name) = held.iter().find(|(name, _)| name == NAME)?;
            return text_in(name);
        }
        let sheet = &self.imprints.get(&under)?.sheet;
        let mut moved = sheet
            .traits
            .iter()
            .filter(|column| column.component == NAME)
            .flat_map(|column| column.rows.iter().zip(&column.values));
        if let Some((_, name)) = moved.find(|(row, _)| **row == id) {
            return text_in(name);
        }
        [&sheet.added, &sheet.drawn].into_iter().find_map(|part| {
            let held = components_of(part);
            text_in(component(held.get(&id)?, NAME)?)
        })
    }
}

/// Returns the `Parent` component of `body`, an imprint's as its sheet gives it.
fn parent_record(body: Body<'_>) -> Option<Record> {
    match body {
        Body::Plain(components) => component(components, PARENT).map(|it| (**it).clone()),
        Body::Imprint(imprint) => {
            let added = components_of(&imprint.sheet.added);
            component(added.get(&imprint.root)?, PARENT).map(|it| (**it).clone())
        }
    }
}

fn text_in(name: &Record) -> Option<String> {
    match bare(name) {
        Record::Str(text) => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::merge::merge_scenes;
    use crate::scene::record::EntityRef;
    use crate::scene::scene_record::PageRecord;

    /// Two entities, the second hung from the first when `is_hung`.
    fn pair(is_hung: bool) -> SceneRecord {
        let [above, below] = [1, 2].map(PersistentId::authored);
        let page = PageRecord {
            components: vec![PARENT.to_owned()],
            rows: vec![below],
            columns: vec![vec![Record::Entity(EntityRef::Id(above)).into()]],
        };
        SceneRecord {
            entities: vec![above, below],
            pages: is_hung.then_some(page).into_iter().collect(),
            ..SceneRecord::default()
        }
    }

    /// A member both moved out of its imprint is in no base: a root is a place one gave it too.
    #[test]
    fn an_entity_new_to_both_and_placed_apart_stands_where_ours_put_it() {
        let nothing = SceneRecord::default();
        for is_hung in [true, false] {
            let (ours, theirs) = (pair(is_hung), pair(!is_hung));
            let merge = merge_scenes(&nothing, &ours, &theirs).expect("both read");
            let [said] = merge.conflicts.as_slice() else {
                panic!("one conflict, not {:?}", merge.conflicts);
            };
            assert_eq!(said.component.as_deref(), Some(PARENT));
            assert_eq!(said.kind, MergeConflictKind::BothChanged);
            let parents = Side::of(&merge.record).parents;
            assert_eq!(!parents.is_empty(), is_hung);
        }
    }
}
