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

//! What a studio says of old saves, applied to one as it is read, before anything of it is laid.
//!
//! See the book: concepts/saves.md, "What a studio says of old saves".

use std::collections::{BTreeMap, BTreeSet, HashMap};

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::defaults::start;
use super::draft::Draft;
use super::forget::{forget, Value};
use super::moved::{move_over, Order};
use super::named::{name_today, path_named};
use super::project::Project;
use super::{Directive, Directives};
use crate::scene::component_registration::Kept;
use crate::scene::declared::DeclaredRecord;
use crate::scene::entity_refs::with_named;
use crate::scene::load::pages::{component, components_of, Pages};
use crate::scene::record::{Record, ReportEntry, ReportKind, SharedRecord};
use crate::scene::save::as_read;
use crate::scene::{GameToOpen, LoadCatalog, SaveFile, SceneRecord, StampSource};

/// Applies to `save`, that of `game`, the directives of the studio it does not note, in order;
/// returns what each changed, or why it could not be applied.
///
/// One applied, or with nothing to do, is noted in `save`. One that could not be changes nothing.
pub(in crate::scene) fn direct(
    save: &mut SaveFile,
    catalog: &LoadCatalog,
    game: &GameToOpen<'_>,
    stamps: &dyn StampSource,
) -> Vec<ReportEntry> {
    let read = game.levels.directives();
    let applied = read.and_then(|directives| apply(save, &directives, catalog, game, stamps));
    applied.unwrap_or_else(|reason| vec![unmet("", reason)])
}

/// Does [`direct`] for `directives`.
///
/// # Errors
///
/// A sheet of the save cannot be read, or written again; nothing of it changed then.
fn apply(
    save: &mut SaveFile,
    directives: &Directives,
    catalog: &LoadCatalog,
    game: &GameToOpen<'_>,
    stamps: &dyn StampSource,
) -> Result<Vec<ReportEntry>, String> {
    let all: Vec<&Directive> = directives.iter().collect();
    let is_new = |directive: &Directive| !save.directives.contains(directive.name());
    if !all.iter().any(|directive| is_new(directive)) {
        return Ok(Vec::new());
    }
    let mut project = Project::new(catalog, game, stamps, &all);
    let mut undone = Undone::default();
    loop {
        match run(save, &all, &undone, &mut project)? {
            Ok((directed, report)) => {
                *save = directed;
                return Ok(report);
            }
            Err(halted) => {
                undone.failed.insert(halted.index, halted.reason);
                undone.sent.insert(halted.sent);
            }
        }
    }
}

/// Applies to `save` the directives of `all` it does not note, but what is `undone`; returns the
/// save and the report.
///
/// An entity sent through a level that has it no more goes all the way, or not at all: the inner
/// error says which of its moves stopped it.
///
/// # Errors
///
/// A sheet of the save cannot be read, or written again.
fn run(
    save: &SaveFile,
    all: &[&Directive],
    undone: &Undone,
    project: &mut Project<'_>,
) -> Result<Result<(SaveFile, Vec<ReportEntry>), Halted>, String> {
    let mut draft = Draft::of(save)?;
    let mut told: Vec<(&str, Change)> = Vec::new();
    let mut report = Vec::new();
    let mut awaited: BTreeMap<usize, Awaited> = BTreeMap::new();
    for (index, directive) in all.iter().enumerate() {
        let name = directive.name();
        if draft.save.directives.contains(name) {
            continue;
        }
        let mut changed = draft.clone();
        let done = match undone.failed.get(&index) {
            Some(reason) => Err(reason.clone()),
            None => follow(&mut changed, &all[index..], project, &undone.staying(index)),
        };
        let done = match done {
            Ok(done) => done,
            Err(reason) => {
                if let Some(Awaited { sent, .. }) = awaited.remove(&index) {
                    return Ok(Err(Halted {
                        index,
                        reason,
                        sent,
                    }));
                }
                report.push(unmet(name, reason));
                continue;
            }
        };
        draft = changed;
        draft.save.directives.insert(name.to_owned());
        for (entity, after) in done.onward {
            // It may have been noted while this one could not be applied.
            let next = index + 1 + after;
            draft.save.directives.remove(all[next].name());
            let sent = (index, entity);
            let through = done.level;
            awaited.insert(next, Awaited { sent, through });
        }
        for (_, change) in &mut told {
            change.entity = done
                .ids
                .get(&change.entity)
                .copied()
                .unwrap_or(change.entity);
        }
        for change in done.changes {
            let is_told = |(_, told): &(&str, Change)| {
                change.was.is_some() && told.was.is_some() && told.entity == change.entity
            };
            if !told.iter().any(is_told) {
                told.push((name, change));
            }
        }
    }
    let draft = draft.but_empty(save);
    for (index, Awaited { sent, through }) in awaited {
        if through.is_some_and(|level| project.is_gone(level) && !draft.places_of(level).is_empty())
        {
            let reason = "something of it stays in a level that is gone".to_owned();
            return Ok(Err(Halted {
                index,
                reason,
                sent,
            }));
        }
    }
    told.retain(|(_, change)| change.was != Some(change.entity));
    let told = told.into_iter().map(|(name, change)| change.told(name));
    Ok(Ok((draft.finished()?, told.chain(report).collect())))
}

/// Has `draft` be as the first of `directives` says; the others are those after it, and
/// `staying` those it is not to send on to one of them.
///
/// # Errors
///
/// Why it cannot be applied; the draft is not to be kept then.
fn follow(
    draft: &mut Draft,
    directives: &[&Directive],
    project: &mut Project<'_>,
    staying: &BTreeSet<PersistentId>,
) -> Result<Done, String> {
    let Some((directive, later)) = directives.split_first() else {
        return Ok(Done::default());
    };
    match directive {
        Directive::Forget {
            level,
            entity,
            component,
            path,
            ..
        } => {
            let path = path_named(project.catalog, component, path.as_deref())?;
            let value = Value {
                component: name_today(component),
                path: path.as_deref(),
            };
            forget(draft, project, (level, *entity), &value).map(Done::from)
        }
        Directive::Moved {
            entity, from, to, ..
        } => {
            let order = Order {
                entity: *entity,
                from,
                to,
                later,
                staying,
            };
            move_over(draft, project, &order)
        }
        Directive::Default {
            component,
            path,
            value,
            ..
        } => {
            let path = path_named(project.catalog, component, Some(path))?;
            let path = path.unwrap_or_default();
            start(draft, project, (name_today(component), &path), value).map(Done::from)
        }
    }
}

/// What is not to be done, for a directive after it could not be applied.
#[derive(Default)]
struct Undone {
    /// Why each of these directives could not be applied.
    failed: BTreeMap<usize, String>,
    /// The entities a directive is not to send through a level.
    sent: BTreeSet<(usize, PersistentId)>,
}

impl Undone {
    /// Returns those the directive `index` is not to send on.
    fn staying(&self, index: usize) -> BTreeSet<PersistentId> {
        let own = self.sent.iter().filter(|(by, _)| *by == index);
        own.map(|(_, entity)| *entity).collect()
    }
}

/// Why an entity did not go all the way.
struct Halted {
    /// The directive that could not be applied.
    index: usize,
    reason: String,
    /// The one that sent the entity to where it starts from, and the entity.
    sent: (usize, PersistentId),
}

/// What a directive has to do, since one before it sent an entity to where it starts from.
struct Awaited {
    sent: (usize, PersistentId),
    /// The level the entity is sent through.
    through: Option<AssetUUID>,
}

/// What following a directive did.
#[derive(Default)]
pub(super) struct Done {
    pub(super) changes: Vec<Change>,
    /// Who each entity it moved is now, by who it was.
    pub(super) ids: HashMap<PersistentId, PersistentId>,
    /// Those it sent through a level that has them no more, each with which directive after it
    /// moves them on.
    pub(super) onward: Vec<(PersistentId, usize)>,
    /// That level.
    pub(super) level: Option<AssetUUID>,
}

impl From<Vec<Change>> for Done {
    fn from(changes: Vec<Change>) -> Self {
        Self {
            changes,
            ..Self::default()
        }
    }
}

/// What a directive changed: whom, in which component, where.
pub(super) struct Change {
    pub(super) entity: PersistentId,
    pub(super) component: Option<String>,
    pub(super) path: String,
    /// Who the entity was, for one a level gave to another.
    pub(super) was: Option<PersistentId>,
}

impl Change {
    fn told(self, directive: &str) -> ReportEntry {
        ReportEntry {
            entity: Some(self.entity),
            component: self.component,
            path: self.path,
            kind: ReportKind::Directed {
                directive: directive.to_owned(),
            },
        }
    }
}

/// Returns `value`, the `component` of `entity`, as this build reads it: every field there, by
/// its name of today.
///
/// # Errors
///
/// It cannot be read.
pub(super) fn read_today(
    entity: PersistentId,
    component_name: &str,
    value: &SharedRecord,
    declared: &[DeclaredRecord],
) -> Result<Record, String> {
    let mut pages = Pages::default();
    pages.push(entity, vec![(component_name.to_owned(), value.clone())]);
    let record = SceneRecord {
        entities: vec![entity],
        pages: pages.pages,
        declared: declared.to_vec(),
        imprints: Vec::new(),
    };
    let read = as_read(&record, with_named(&record), Kept::Game, declared);
    let (read, _) = read.map_err(|failure| failure.message)?;
    let held = components_of(&read);
    let held = held
        .get(&entity)
        .and_then(|held| component(held, name_today(component_name)));
    let held = held.ok_or_else(|| format!("`{component_name}` does not read"))?;
    Ok(held.clone().into_record())
}

fn unmet(directive: &str, reason: String) -> ReportEntry {
    ReportEntry {
        entity: None,
        component: None,
        path: String::new(),
        kind: ReportKind::DirectiveUnmet {
            directive: directive.to_owned(),
            reason,
        },
    }
}
