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

//! Taking a sheet: what differs between a level and the world made from it.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::child_order::{places, ChildOrder};
use super::hierarchy::{children_of, Children};
use super::leaf_path::LeafPath;
use super::leaves::walk;
use super::merging::Merging;
use super::rules::Rules;
use super::side::{Held, RecordSide, Side, WorldSide};
use super::tolerance::is_a_nudge;
use super::{Digest, RemovedComponents, Sheet, TraitColumn};
use crate::scene::capture::SaveError;
use crate::scene::component_registration::registration_named;
use crate::scene::declared::{described, DeclaredRecord};
use crate::scene::entity_refs::refers;
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::Pages;
use crate::scene::record::{same, EntityRef, Record};
use crate::scene::scene_record::SceneRecord;
use crate::scene::stamp::referring;

impl Sheet {
    /// Returns how `now` differs from `below`.
    ///
    /// Both are records as this build reads them, entities in capture order.
    pub fn between(below: &SceneRecord, now: &SceneRecord) -> Sheet {
        Self::between_without(below, now, &HashSet::new())
    }

    /// Does [`between`](Self::between), no one answering to those of `nobody`: a value naming
    /// one in `below` names no one in `now`.
    pub(in crate::scene) fn between_without(
        below: &SceneRecord,
        now: &SceneRecord,
        nobody: &HashSet<PersistentId>,
    ) -> Sheet {
        let sides = (&mut RecordSide::new(below), &mut RecordSide::new(now));
        match Self::between_sides(sides.0, sides.1, &now.declared, nobody) {
            Ok(sheet) => sheet,
            Err(never) => match never {},
        }
    }

    /// Returns how the world `now` differs from `below`, neither ever held whole as a record.
    ///
    /// `declared` is how the components `now` declares while it runs are declared. No one in
    /// `now` answers to those of `nobody`: a value naming one there names no one here.
    pub(in crate::scene) fn between_worlds(
        mut below: WorldSide<'_>,
        mut now: WorldSide<'_>,
        declared: &[DeclaredRecord],
        nobody: &HashSet<PersistentId>,
    ) -> Result<Sheet, SaveError> {
        Self::between_sides(&mut below, &mut now, declared, nobody)
    }

    /// Returns how `now` differs from `below`, each entity read, compared and let go.
    fn between_sides<B: Side, N: Side<Error = B::Error>>(
        below: &mut B,
        now: &mut N,
        declared: &[DeclaredRecord],
        nobody: &HashSet<PersistentId>,
    ) -> Result<Sheet, B::Error> {
        let in_level: HashSet<PersistentId> = below.entities().iter().copied().collect();
        let entities = now.entities().to_vec();

        let mut traits = Traits::over(nobody, declared);
        let mut drawn = Part::default();
        let mut added = Part::default();
        let mut witnesses = Part::default();
        let mut removed = Vec::new();
        for id in &entities {
            let held = now.components(*id)?;
            if !in_level.contains(id) {
                drawn.push(
                    *id,
                    held.into_iter()
                        .map(owned)
                        .map(|(n, v)| (n, v.into()))
                        .collect(),
                );
                continue;
            }
            let was = below.components(*id)?;
            let gone: Vec<String> = was
                .iter()
                .filter(|(name, _)| find(&held, name).is_none())
                .map(|(name, _)| (*name).to_owned())
                .collect();
            if !gone.is_empty() {
                removed.push(RemovedComponents {
                    entity: *id,
                    components: gone,
                });
            }
            let mut given = Vec::new();
            let mut checked = Vec::new();
            for (name, value) in held {
                match find(&was, name) {
                    Some(old) if same(old, &value) => {}
                    Some(old) => {
                        if traits.compare(*id, name, old, &value) {
                            checked.push(owned((name, value)));
                        }
                    }
                    None => given.push(owned((name, value))),
                }
            }
            if !given.is_empty() {
                added.push(
                    *id,
                    given
                        .into_iter()
                        .map(|(n, v): (String, Record)| (n, v.into()))
                        .collect(),
                );
            }
            if !checked.is_empty() {
                witnesses.push(
                    *id,
                    checked
                        .into_iter()
                        .map(|(n, v): (String, Record)| (n, v.into()))
                        .collect(),
                );
            }
        }

        let alive: HashSet<PersistentId> = entities.iter().copied().collect();
        let erased = below.entities().iter().filter(|id| !alive.contains(id));
        Ok(Sheet {
            declared: traits.declared(),
            traits: traits.columns(),
            orders: orders(&placed_in(below), &placed_in(now), &entities, &in_level),
            drawn: drawn.record(declared),
            added: added.record(declared),
            removed,
            erased: erased.copied().collect(),
            witnesses: witnesses.record(declared),
            redeclared: Vec::new(),
        })
    }
}

/// Returns the component named `name` of `held`, sorted by name.
fn find<'h>(held: &'h Held<'_>, name: &str) -> Option<&'h Record> {
    let at = held.binary_search_by_key(&name, |(known, _)| known).ok()?;
    Some(&held[at].1)
}

fn owned((name, value): (&str, Cow<'_, Record>)) -> (String, Record) {
    (name.to_owned(), value.into_owned())
}

/// The trait columns being filled, and where each is.
struct Traits<'n> {
    /// Those the level names that no one answers to.
    nobody: &'n HashSet<PersistentId>,
    /// How the components scripts declare are declared.
    declarations: &'n [DeclaredRecord],
    columns: Vec<TraitColumn>,
    /// The level's values of each column, and whether the column keeps them.
    former: Vec<(Vec<Record>, bool)>,
    by_leaf: HashMap<String, HashMap<LeafPath, usize>>,
}

impl<'n> Traits<'n> {
    fn over(nobody: &'n HashSet<PersistentId>, declarations: &'n [DeclaredRecord]) -> Self {
        Self {
            nobody,
            declarations,
            columns: Vec::new(),
            former: Vec::new(),
            by_leaf: HashMap::new(),
        }
    }

    /// Adds each leaf where `value` differs from `old`, the component `name` of `entity`.
    ///
    /// Returns whether it added one to a component that declares a check.
    fn compare(&mut self, entity: PersistentId, name: &str, old: &Record, value: &Record) -> bool {
        let registration = registration_named(name);
        let rules = Rules::of(name, self.declarations);
        let nobody = self.nobody;
        let (columns, former) = (&mut self.columns, &mut self.former);
        let by_path = self.by_leaf.entry(name.to_owned()).or_default();
        let mut moved = false;
        walk(rules, old, value, &mut |path, below, now| {
            if is_a_nudge(rules, path, below, now) || is_lost(nobody, below, now) {
                return;
            }
            moved = true;
            let index = match by_path.get(path) {
                Some(known) => *known,
                None => {
                    let known = columns.len();
                    columns.push(TraitColumn {
                        component: name.to_owned(),
                        path: path.clone(),
                        ..TraitColumn::default()
                    });
                    former.push((Vec::new(), false));
                    by_path.insert(path.clone(), known);
                    known
                }
            };
            let column = &mut columns[index];
            column.rows.push(entity);
            column.below.push(Digest::of(below));
            column.values.push(now.clone());
            let (was, kept) = &mut former[index];
            was.push(below.clone());
            // A copy of an imprint names its own entities: the digest of a
            // reference is taken again from the value.
            *kept |= refers(below)
                || [below, now]
                    .iter()
                    .all(|value| Merging::of(rules, path, value).needs_the_former());
        });
        moved && registration.is_some_and(|registration| registration.check.is_some())
    }

    /// Returns the declarations of the components the columns name.
    fn declared(&self) -> Vec<DeclaredRecord> {
        let named: HashSet<&str> = self
            .columns
            .iter()
            .map(|column| column.component.as_str())
            .collect();
        self.declarations
            .iter()
            .filter(|declared| named.contains(declared.name.as_str()))
            .cloned()
            .collect()
    }

    /// Returns the columns, each with the level's values where they are needed.
    fn columns(self) -> Vec<TraitColumn> {
        let mut columns = self.columns;
        for (column, (was, kept)) in columns.iter_mut().zip(self.former) {
            if kept {
                column.was = was;
            }
        }
        columns
    }
}

/// Returns whether `now` is `below` but for those of `nobody` it named, who are no more.
fn is_lost(nobody: &HashSet<PersistentId>, below: &Record, now: &Record) -> bool {
    let to = |id| match nobody.contains(&id) {
        true => EntityRef::Outside,
        false => EntityRef::Id(id),
    };
    !nobody.is_empty() && refers(below) && same(&referring(below, &to), now)
}

/// A record being filled, entity by entity.
#[derive(Default)]
struct Part {
    entities: Vec<PersistentId>,
    pages: Pages,
}

impl Part {
    fn push(&mut self, id: PersistentId, components: OwnedComponents) {
        self.entities.push(id);
        self.pages.push(id, components);
    }

    fn record(self, declared: &[DeclaredRecord]) -> SceneRecord {
        SceneRecord {
            entities: self.entities,
            imprints: Vec::new(),
            declared: described(&self.pages.pages, declared),
            pages: self.pages.pages,
        }
    }
}

/// Returns the children of each parent of `side`, one whose parent it lacks among the roots.
fn placed_in(side: &impl Side) -> Children {
    let held: HashSet<PersistentId> = side.entities().iter().copied().collect();
    children_of(side.entities(), |id| {
        side.parent(id).filter(|parent| held.contains(parent))
    })
}

/// Returns the places `now`'s children take otherwise than `below`'s, parent by parent.
///
/// Under a parent the sheet makes there is no level's order: the children it
/// makes too are listed in theirs already.
fn orders(
    below: &Children,
    now: &Children,
    entities: &[PersistentId],
    in_level: &HashSet<PersistentId>,
) -> Vec<ChildOrder> {
    let made = |children: &[PersistentId]| -> Vec<PersistentId> {
        children
            .iter()
            .filter(|child| !in_level.contains(child))
            .copied()
            .collect()
    };
    std::iter::once(None)
        .chain(entities.iter().copied().map(Some))
        .filter_map(|parent| {
            let children = now.get(&parent)?;
            let placed = if parent.is_some_and(|parent| !in_level.contains(&parent)) {
                places(&made(children), children)
            } else {
                places(below.get(&parent).map_or(&[][..], Vec::as_slice), children)
            };
            (!placed.is_empty()).then_some(ChildOrder { parent, placed })
        })
        .collect()
}
