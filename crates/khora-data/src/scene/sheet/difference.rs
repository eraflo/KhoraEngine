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

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::child_order::{places, ChildOrder};
use super::hierarchy::{children_of, named_by, Children, PARENT};
use super::leaf_path::LeafPath;
use super::leaves::walk;
use super::merging::Merging;
use super::tolerance::is_a_nudge;
use super::{Digest, RemovedComponents, Sheet, TraitColumn};
use crate::scene::component_registration::registration_named;
use crate::scene::declared::{described, DeclaredRecord};
use crate::scene::entity_refs::refers;
use crate::scene::pages::{component, components_of, owned, Components, Pages};
use crate::scene::record::{same, Record};
use crate::scene::scene_record::SceneRecord;

impl Sheet {
    /// Returns how `now` differs from `below`.
    ///
    /// Both are records as this build reads them, entities in capture order.
    pub fn between(below: &SceneRecord, now: &SceneRecord) -> Sheet {
        let level = components_of(below);
        let world = components_of(now);
        let in_level: HashSet<PersistentId> = below.entities.iter().copied().collect();
        let alive: HashSet<PersistentId> = now.entities.iter().copied().collect();
        let nothing = Components::new();

        let mut traits = Traits::default();
        let mut drawn = Part::default();
        let mut added = Part::default();
        let mut witnesses = Part::default();
        let mut removed = Vec::new();
        for id in &now.entities {
            let held = world.get(id).unwrap_or(&nothing);
            if !in_level.contains(id) {
                drawn.push(*id, owned(held));
                continue;
            }
            let was = level.get(id).unwrap_or(&nothing);
            let mut given = Vec::new();
            let mut checked = Vec::new();
            for (name, value) in held {
                let own = || ((*name).to_owned(), (*value).clone());
                match component(was, name) {
                    Some(old) if same(old, value) => {}
                    Some(old) => {
                        if traits.compare(*id, name, old, value) {
                            checked.push(own());
                        }
                    }
                    None => given.push(own()),
                }
            }
            if !given.is_empty() {
                added.push(*id, given);
            }
            if !checked.is_empty() {
                witnesses.push(*id, checked);
            }
            let gone: Vec<String> = was
                .iter()
                .filter(|(name, _)| component(held, name).is_none())
                .map(|(name, _)| (*name).to_owned())
                .collect();
            if !gone.is_empty() {
                removed.push(RemovedComponents {
                    entity: *id,
                    components: gone,
                });
            }
        }

        Sheet {
            declared: traits.declared(&now.declared),
            traits: traits.columns(),
            orders: orders(
                &placed_in(&below.entities, &level),
                &placed_in(&now.entities, &world),
                &now.entities,
                &in_level,
            ),
            drawn: drawn.record(&now.declared),
            added: added.record(&now.declared),
            removed,
            erased: below
                .entities
                .iter()
                .filter(|id| !alive.contains(id))
                .copied()
                .collect(),
            witnesses: witnesses.record(&now.declared),
            redeclared: Vec::new(),
        }
    }
}

/// The trait columns being filled, and where each is.
#[derive(Default)]
struct Traits<'r> {
    columns: Vec<TraitColumn>,
    /// The level's values of each column, and whether the column keeps them.
    former: Vec<(Vec<&'r Record>, bool)>,
    by_leaf: HashMap<&'r str, HashMap<LeafPath, usize>>,
}

impl<'r> Traits<'r> {
    /// Adds each leaf where `value` differs from `old`, the component `name` of `entity`.
    ///
    /// Returns whether it added one to a component that declares a check.
    fn compare(
        &mut self,
        entity: PersistentId,
        name: &'r str,
        old: &'r Record,
        value: &'r Record,
    ) -> bool {
        let registration = registration_named(name);
        let rules = registration.map_or(&[][..], |registration| registration.merge);
        let (columns, former) = (&mut self.columns, &mut self.former);
        let by_path = self.by_leaf.entry(name).or_default();
        let mut moved = false;
        walk(rules, old, value, &mut |path, below, now| {
            if is_a_nudge(rules, path, below, now) {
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
                    former.push((Vec::new(), Merging::of(rules, path, now).needs_the_former()));
                    by_path.insert(path.clone(), known);
                    known
                }
            };
            let column = &mut columns[index];
            column.rows.push(entity);
            column.below.push(Digest::of(below));
            column.values.push(now.clone());
            let (was, kept) = &mut former[index];
            was.push(below);
            // A copy of an imprint names its own entities: the digest of a
            // reference is taken again from the value.
            *kept |= refers(below);
        });
        moved && registration.is_some_and(|registration| registration.check.is_some())
    }

    /// Returns the declarations among `declared` of the components the columns name.
    fn declared(&self, declared: &[DeclaredRecord]) -> Vec<DeclaredRecord> {
        let named: HashSet<&str> = self
            .columns
            .iter()
            .map(|column| column.component.as_str())
            .collect();
        declared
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
                column.was = was.into_iter().cloned().collect();
            }
        }
        columns
    }
}

/// A record being filled, entity by entity.
#[derive(Default)]
struct Part {
    entities: Vec<PersistentId>,
    pages: Pages,
}

impl Part {
    fn push(&mut self, id: PersistentId, components: Vec<(String, Record)>) {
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

/// Returns the children of each parent of a record, one whose parent it lacks among the roots.
fn placed_in(
    entities: &[PersistentId],
    components: &HashMap<PersistentId, Components<'_>>,
) -> Children {
    let held: HashSet<PersistentId> = entities.iter().copied().collect();
    children_of(entities, |id| {
        components
            .get(&id)
            .and_then(|components| component(components, PARENT))
            .and_then(named_by)
            .filter(|parent| held.contains(parent))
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
