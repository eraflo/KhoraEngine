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

//! A value the studio takes back: what the player made of it goes from each place of its level,
//! and from whoever carried it elsewhere.

use std::collections::BTreeSet;

use khora_core::ecs::PersistentId;

use super::applying::{read_today, Change};
use super::back_home::note_back_home;
use super::draft::{key_of, Draft};
use super::named::name_today;
use super::project::Project;
use super::values::{held_at, is_in, steps};
use crate::scene::component_registration::registration_named;
use crate::scene::declared::DeclaredRecord;
use crate::scene::dormant::{give, retain};
use crate::scene::pages::components_of;
use crate::scene::record::{Record, SharedRecord};
use crate::scene::sheet::{leaf_mut, path_today, walk, LeafPath, Sheet, TraitColumn, PARENT};
use crate::scene::{collapse, expand, SaveRecord, SceneRecord, StampSource};

/// The value to forget: a component by its name of today, or what is at a path in it.
pub(super) struct Value<'d> {
    pub(super) component: &'d str,
    pub(super) path: Option<&'d str>,
}

impl Value<'_> {
    fn at(&self, entity: PersistentId, path: impl Into<String>) -> Change {
        Change {
            entity,
            component: Some(self.component.to_owned()),
            path: path.into(),
            was: None,
        }
    }
}

/// Has `draft` say nothing of `value` for the `entity` of `level`, wherever it is.
///
/// # Errors
///
/// The level or a stamp cannot be read, or the save holds the value in a greater one.
pub(super) fn forget(
    draft: &mut Draft,
    project: &mut Project<'_>,
    (level, entity): (&str, PersistentId),
    value: &Value<'_>,
) -> Result<Vec<Change>, String> {
    let id = project.level_named(level)?;
    let mut changes = Vec::new();
    for place in draft.places_of(id) {
        let read = project.level(place, id)?;
        let known = match read.level.key(entity) {
            Some(known) => vec![known],
            // The id a report gives.
            None if read.level.holds(entity) => vec![entity],
            None if !read.level.gaps().is_empty() => {
                return Err("a stamp of its level is missing".to_owned());
            }
            None => {
                let within = place.map(|zone| PersistentId::within(zone.as_id(), entity));
                within.into_iter().chain([entity]).collect()
            }
        };
        let key = key_of(place);
        for known in &known {
            let mut sheet = SaveRecord::clone(&draft.sheet(key));
            let forgotten = forget_in(&mut sheet.sheet, *known, value)?;
            if !forgotten.is_empty() {
                draft.set(key, sheet);
                if value.component == PARENT {
                    let back = BTreeSet::from([*known]);
                    note_back_home(draft, project, (place, id), &back)?;
                }
                changes.extend(forgotten);
            }
        }
        let away = draft.save.away.iter();
        let away = away.filter(|away| (away.home, away.level) == (place, id));
        let away = away.filter(|away| known.iter().any(|known| away.ids.contains(known)));
        for away in away.cloned().collect::<Vec<_>>() {
            let held = away.read(&project.levels)?;
            let known = known.iter().filter(|known| away.ids.contains(known));
            for known in known {
                let was = Was::of(&held, *known, value);
                changes.extend(give_back(draft, *known, value, &was, project.stamps)?);
            }
        }
    }
    Ok(changes)
}

/// Has `sheet`, over the level of `entity`, say nothing of `value`; returns what it said.
///
/// # Errors
///
/// It holds the value inside a greater one.
fn forget_in(
    sheet: &mut Sheet,
    entity: PersistentId,
    value: &Value<'_>,
) -> Result<Vec<Change>, String> {
    // One it draws whole came back from elsewhere: it takes the value it left with.
    if sheet.drawn.entities.contains(&entity) {
        return Ok(Vec::new());
    }
    let mut changes = Vec::new();
    for column in &mut sheet.traits {
        if name_today(&column.component) != value.component {
            continue;
        }
        let Some(row) = column.rows.iter().position(|id| *id == entity) else {
            continue;
        };
        let known = registration_named(&column.component);
        let path = known.map_or_else(|| column.path.clone(), |it| path_today(it, &column.path));
        let path = path.to_string();
        let is_forgotten = value.path.is_none_or(|group| is_in(&path, group));
        if !is_forgotten {
            let within = value.path.filter(|wanted| is_within(wanted, &path));
            let inner = within.map(|wanted| wanted[path.len()..].trim_start_matches('.'));
            let mut whole = column.values[row].clone();
            if inner.is_some_and(|inner| held_at(&mut whole, &steps(inner)).is_some()) {
                return Err(held_whole(value, &path));
            }
            continue;
        }
        remove_row(column, row);
        changes.push(value.at(entity, path));
    }
    sheet.traits.retain(|column| !column.rows.is_empty());
    let is_its = |id, name: &str| id == entity && name_today(name) == value.component;
    if value.path.is_none() {
        let added = components_of(&sheet.added);
        let mut given = added.get(&entity).into_iter().flatten();
        let is_put_on = given.any(|(name, _)| is_its(entity, name));
        let mut removed = sheet.removed.iter();
        let is_taken_off =
            removed.any(|one| one.components.iter().any(|name| is_its(one.entity, name)));
        if is_put_on || is_taken_off {
            changes.push(value.at(entity, ""));
        }
        retain(sheet, |id, name| !is_its(id, name));
    } else if !changes.is_empty() {
        // Whole, as the player had it: it holds what is forgotten.
        let witnesses = std::mem::take(&mut sheet.witnesses);
        let mut kept = Sheet {
            witnesses,
            ..Sheet::default()
        };
        retain(&mut kept, |id, name| !is_its(id, name));
        sheet.witnesses = kept.witnesses;
    }
    Ok(changes)
}

/// Returns whether `path` goes on inside the value at `outer`, empty for the whole component.
fn is_within(path: &str, outer: &str) -> bool {
    path != outer && (outer.is_empty() || is_in(path, outer))
}

/// Returns why `value`, inside the one at `path`, cannot be forgotten.
fn held_whole(value: &Value<'_>, path: &str) -> String {
    let what = match path.is_empty() {
        true => value.component,
        false => path,
    };
    format!("a save holds `{what}` as one value")
}

fn remove_row(column: &mut TraitColumn, row: usize) {
    column.rows.remove(row);
    column.below.remove(row);
    column.values.remove(row);
    if !column.was.is_empty() {
        column.was.remove(row);
    }
}

/// A component as the level of one that left it had it; none when it had none.
struct Was {
    held: Option<SharedRecord>,
    declared: Vec<DeclaredRecord>,
}

impl Was {
    fn of(level: &SceneRecord, entity: PersistentId, value: &Value<'_>) -> Self {
        let held = components_of(level);
        let mut held = held.get(&entity).into_iter().flatten();
        let held = held.find(|(name, _)| name_today(name) == value.component);
        Self {
            held: held.map(|(_, held)| (*held).clone()),
            declared: level.declared.clone(),
        }
    }
}

/// Has whichever sheet draws `entity`, away from its level, give `value` as `was` had it.
///
/// # Errors
///
/// It is part of an imprint whose stamp cannot be read.
fn give_back(
    draft: &mut Draft,
    entity: PersistentId,
    value: &Value<'_>,
    was: &Was,
    stamps: &dyn StampSource,
) -> Result<Vec<Change>, String> {
    let mut lacking = None;
    for key in draft.keys() {
        let mut save = SaveRecord::clone(&draft.sheet(key));
        let mut is_root = false;
        for imprint in &mut save.imprints {
            is_root |= imprint.root == entity;
            let made = SceneRecord {
                entities: vec![imprint.root],
                imprints: vec![imprint.clone()],
                ..SceneRecord::default()
            };
            let mut made = match expand(&made, stamps) {
                Ok(made) => made,
                Err(failure) => {
                    lacking = Some(failure.message);
                    continue;
                }
            };
            if !made.entities.contains(&entity) {
                continue;
            }
            let Some(change) = give_in(&mut made, entity, value, was)? else {
                return Ok(Vec::new());
            };
            let made = collapse(&made, stamps).map_err(|error| error.to_string())?;
            let is_whole = made.entities == [imprint.root];
            let linked: Result<[_; 1], _> = made.imprints.try_into();
            let linked = linked.ok().filter(|_| is_whole);
            let [linked] = linked.ok_or("its imprint cannot be written again")?;
            *imprint = linked;
            draft.set(key, save);
            return Ok(vec![change]);
        }
        if !is_root && save.sheet.drawn.entities.contains(&entity) {
            let Some(change) = give_in(&mut save.sheet.drawn, entity, value, was)? else {
                return Ok(Vec::new());
            };
            draft.set(key, save);
            return Ok(vec![change]);
        }
    }
    // Drawn nowhere, it waits for a stamp, or is no more.
    lacking.map_or(Ok(Vec::new()), Err)
}

/// Has the part of `now` at `path` be as in `then`, two states of the component of `value`, value
/// by value as a sheet tells them apart; returns whether it was not.
///
/// # Errors
///
/// It is inside a value that a sheet holds whole, and that differs.
fn take_back(
    now: &mut Record,
    then: &Record,
    value: &Value<'_>,
    group: &str,
) -> Result<bool, String> {
    let rules = registration_named(value.component).map_or(&[][..], |known| known.merge);
    let mut former: Vec<(LeafPath, Record)> = Vec::new();
    let mut whole = None;
    walk(rules, then, now, &mut |path, was, held| {
        let at = path.to_string();
        if is_in(&at, group) {
            former.push((path.clone(), was.clone()));
        } else if is_within(group, &at) {
            let inner = steps(&group[at.len()..]);
            if held_at(&mut held.clone(), &inner).is_some() {
                whole = Some(held_whole(value, &at));
            }
        }
    });
    if let Some(why) = whole {
        return Err(why);
    }
    for (path, was) in &former {
        if let Some(leaf) = leaf_mut(now, path) {
            *leaf = was.clone();
        }
    }
    Ok(!former.is_empty())
}

/// Has `record` give `value` of `entity` as `was` had it; `None` when it does already.
fn give_in(
    record: &mut SceneRecord,
    entity: PersistentId,
    value: &Value<'_>,
    was: &Was,
) -> Result<Option<Change>, String> {
    let held = components_of(record);
    let mut held = held.get(&entity).into_iter().flatten();
    let held = held.find(|(name, _)| name_today(name) == value.component);
    let now = held.map(|(_, held)| (*held).clone());
    let given = match (value.path, &now, &was.held) {
        (None, now, was) if now == was => return Ok(None),
        (None, _, was) => was.clone(),
        (Some(group), Some(now), Some(then)) => {
            let (name, path) = (value.component, steps(group));
            let as_it_is = |value: &SharedRecord, declared: &[DeclaredRecord]| {
                let mut value = value.clone().into_record();
                if held_at(&mut value, &path).is_some() {
                    return Ok(value);
                }
                // Under a former name, or newer than the save.
                read_today(entity, name, &value.into(), declared)
            };
            let mut now = as_it_is(now, &record.declared)?;
            let then = as_it_is(then, &was.declared)?;
            if !take_back(&mut now, &then, value, group)? {
                return Ok(None);
            }
            Some(now.into())
        }
        // Put on or taken off since: there is no such value to give back.
        (Some(_), _, _) => return Ok(None),
    };
    let mut whole = Sheet {
        drawn: std::mem::take(record),
        ..Sheet::default()
    };
    retain(&mut whole, |id, name| {
        id != entity || name_today(name) != value.component
    });
    *record = whole.drawn;
    let declared = was.declared.iter();
    let declared = declared.filter(|one| one.name == value.component);
    let is_known =
        |one: &DeclaredRecord| record.declared.iter().any(|known| known.name == one.name);
    let declared: Vec<_> = declared.filter(|one| !is_known(one)).cloned().collect();
    record.declared.extend(declared);
    let given = given.map(|given| (value.component.to_owned(), given));
    give(record, entity, given.into_iter().collect());
    Ok(Some(value.at(entity, value.path.unwrap_or_default())))
}
