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

//! An entity that lives in another level since: what a save says of it is told of the one its new
//! level holds.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};

use super::applying::{Change, Done};
use super::back_home::note_back_home;
use super::draft::{key_of, Draft};
use super::listed::Listed;
use super::onward::{holds, next_move, where_it_went};
use super::project::Project;
use super::whereabouts::{hierarchy_of, Whereabouts};
use super::Directive;
use crate::scene::dormant::{forget_the_parent, give, put_back, retain, taken_out, Needs};
use crate::scene::entity_refs::{named_in, referenced};
use crate::scene::load::pages::{component, components_of};
use crate::scene::record::SharedRecord;
use crate::scene::sheet::{children_of, named_by, Sheet, PARENT};
use crate::scene::stamp::{remap_record, remap_sheet};
use crate::scene::zone::{travellers_of, ZoneLevel};
use crate::scene::{
    read_scene_file, write_scene_file, Away, CompactEncoding, SaveRecord, SavedZone, SheetKey,
    StampSource,
};

/// Who a move is of: their identity in the level they leave, and in the one they go to.
type Ids = HashMap<PersistentId, PersistentId>;

/// An entity to move, as a directive says it.
pub(super) struct Order<'d> {
    pub(super) entity: PersistentId,
    pub(super) from: &'d str,
    pub(super) to: &'d str,
    /// The directives after it.
    pub(super) later: &'d [&'d Directive],
    /// Those not to send through `to`.
    pub(super) staying: &'d BTreeSet<PersistentId>,
}

/// Has what `draft` says of the entity of `order`, and of all its new level hangs from it, be of
/// its new level and no more of the former.
///
/// The new level may have it no more, when a later directive moves it on: who goes with it is then
/// told by the last level it went to.
///
/// # Errors
///
/// It cannot be told who it was or who it is, or the save speaks of who it is already.
pub(super) fn move_over(
    draft: &mut Draft,
    project: &mut Project<'_>,
    order: &Order<'_>,
) -> Result<Done, String> {
    let Order {
        entity,
        from,
        to,
        later,
        staying,
    } = *order;
    let ids = (project.level_named(from)?, project.level_named(to)?);
    if ids.0 == ids.1 {
        return Err(format!("`{from}` and `{to}` are one level"));
    }
    let last = where_it_went(project, entity, to, later);
    let last_id = project.level_named(last)?;
    if last_id == ids.0 {
        // It came back.
        return Ok(Done::default());
    }
    let several = |level: &str| format!("the game opened several zones from `{level}`");
    let home = match draft.places_of(ids.0)[..] {
        [] => return Ok(Done::default()),
        [one] => one,
        _ => return Err(several(from)),
    };
    let own = ZoneId::of_level(ids.1);
    let (dest, is_new) = match draft.places_of(ids.1)[..] {
        [] => (Some(own), true),
        [one] => (one, false),
        _ => return Err(several(to)),
    };
    if is_new && draft.save.zones.iter().any(|saved| saved.zone == own) {
        return Err(format!("the zone of `{to}` was opened from another level"));
    }
    if project.level(home, ids.0)?.level.key(entity).is_some() {
        return Err(format!("`{from}` holds it still"));
    }
    let now = project.level(dest, last_id)?;
    let root = now.level.key(entity);
    let root = root.ok_or_else(|| format!("`{last}` does not hold it"))?;
    let then = project.level(home, last_id)?;
    let was = then.level.key(entity);
    let mut map = keys(&now.level, &then.level, root);
    let mut onward = Vec::new();
    if last_id != ids.1 {
        if staying.contains(&entity) {
            return Err("it could not be moved on from there".to_owned());
        }
        onward.extend(next_move(project, entity, to, later).map(|(after, _)| (entity, after)));
    }
    onward.extend(also_going_on(project, order, (home, dest), &mut map)?);
    let mut moving = Move {
        home,
        dest,
        level: ids.1,
        root,
        map,
        is_new,
        is_passing: last_id != ids.1,
        untied: BTreeSet::new(),
    };
    let is_spoken_of = moving.is_spoken_of(draft);
    let is_renamed = moving.rename(draft, ids.0)?;
    if is_renamed && is_spoken_of {
        return Err(format!("the save says something of it in `{to}` already"));
    }
    let there = project.level(dest, ids.1)?;
    let is_taken = moving.take_over(draft, &there.level, project.stamps)?;
    for place in [(home, ids.0), (dest, ids.1)] {
        note_back_home(draft, project, place, &moving.untied)?;
    }
    if !is_renamed && !is_taken {
        return Ok(Done::default());
    }
    let change = |entity, component: Option<&str>, was| Change {
        entity,
        component: component.map(str::to_owned),
        path: String::new(),
        was,
    };
    let untied = moving.untied.into_iter();
    let untied = untied.map(|id| change(id, Some(PARENT), None));
    let moved = change(root, None, was.or(Some(root)));
    Ok(Done {
        changes: std::iter::once(moved).chain(untied).collect(),
        ids: moving.map,
        onward,
        level: Some(ids.1),
    })
}

/// Adds to `map` those that hung from the entity of `order`, and that went on from there without
/// it; returns each with which later directive moved it on.
fn also_going_on(
    project: &mut Project<'_>,
    order: &Order<'_>,
    (home, dest): (Option<ZoneId>, Option<ZoneId>),
    map: &mut Ids,
) -> Result<Vec<(PersistentId, usize)>, String> {
    let Order {
        from, to, later, ..
    } = *order;
    let mut going = Vec::new();
    for (after, directive) in later.iter().enumerate() {
        let Directive::Moved {
            entity, to: next, ..
        } = directive
        else {
            continue;
        };
        let is_next = next_move(project, *entity, to, later).is_some_and(|(at, _)| at == after);
        let is_sent = is_next && *entity != order.entity && !order.staying.contains(entity);
        if !is_sent || holds(project, to, *entity) || holds(project, from, *entity) {
            continue;
        }
        let last = where_it_went(project, *entity, next, &later[after + 1..]);
        let last = project.level_named(last)?;
        let (now, then) = (project.level(dest, last)?, project.level(home, last)?);
        let Some(root) = now.level.key(*entity) else {
            continue;
        };
        let known = map.len();
        let hung = keys(&now.level, &then.level, root).into_iter();
        map.extend(hung.filter(|(then, now)| then != now));
        if map.len() > known {
            going.push((*entity, after));
        }
    }
    Ok(going)
}

/// Returns who `root` and all that hangs from it in `now` are there, by who they would be in the
/// place `then` is the same level read for.
fn keys(now: &ZoneLevel, then: &ZoneLevel, root: PersistentId) -> Ids {
    let held = components_of(now.whole());
    let parent = |id| named_by(component(held.get(&id)?, PARENT)?);
    let children = children_of(&now.whole().entities, parent);
    let mut met = HashSet::from([root]);
    let mut next = vec![root];
    while let Some(one) = next.pop() {
        let under = children.get(&Some(one)).into_iter().flatten().copied();
        next.extend(under.filter(|id| met.insert(*id)));
    }
    let written = now.keys();
    let written = written.filter(|(_, id)| met.contains(id));
    written
        .filter_map(|(raw, id)| Some((then.key(raw)?, id)))
        .collect()
}

/// Entities going from a place to another.
struct Move {
    home: Option<ZoneId>,
    dest: Option<ZoneId>,
    /// The level of `dest`.
    level: AssetUUID,
    /// The one moved, as `dest` knows it.
    root: PersistentId,
    map: Ids,
    /// Whether `dest` was never opened.
    is_new: bool,
    /// Whether they only go through `dest`, a later directive moving them on.
    is_passing: bool,
    /// Those the player had hung across what goes and what stays: each is where its level has it.
    untied: BTreeSet<PersistentId>,
}

impl Move {
    /// Returns whether `draft` says something of who they are in the place they go to.
    fn is_spoken_of(&self, draft: &Draft) -> bool {
        let renamed = self.map.iter().filter(|(then, now)| then != now);
        let renamed: HashSet<PersistentId> = renamed.map(|(_, now)| *now).collect();
        let is_away = |away: &Arc<Away>| !away.ids.is_disjoint(&renamed.iter().copied().collect());
        if draft.save.away.iter().any(is_away) {
            return true;
        }
        let save = draft.sheet(key_of(self.dest));
        let sheet = &save.sheet;
        let records = [&sheet.drawn, &sheet.added, &sheet.witnesses];
        let told = records.into_iter().flat_map(|record| &record.entities);
        let told = told
            .chain(sheet.traits.iter().flat_map(|column| &column.rows))
            .chain(sheet.removed.iter().map(|removed| &removed.entity))
            .chain(&sheet.erased);
        let ordered = sheet
            .orders
            .iter()
            .filter_map(|order| order.parent.as_ref());
        let mut told = told.chain(ordered);
        told.any(|id| renamed.contains(id))
    }

    /// Has everything in `draft` call them who they are, and those away from the level `from` be
    /// away from their new one; returns whether anything did.
    fn rename(&self, draft: &mut Draft, from: AssetUUID) -> Result<bool, String> {
        let mut is_changed = false;
        for key in draft.keys() {
            let former = draft.sheet(key);
            let save = renamed(&former, &self.map);
            if save != *former {
                draft.set(key, save);
                is_changed = true;
            }
        }
        let to = |id: &mut PersistentId| *id = self.map.get(id).copied().unwrap_or(*id);
        let save = &mut draft.save;
        let zones = save.zones.iter_mut();
        let names = zones.flat_map(|saved| {
            saved.asleep.iter_mut().for_each(to);
            saved.guests.iter_mut().for_each(to);
            &mut saved.names
        });
        for (called, who) in names.chain(&mut save.names) {
            to(called);
            to(who);
        }
        save.waiting.iter_mut().for_each(to);

        let mut away = Vec::with_capacity(save.away.len());
        for one in &save.away {
            let is_from = (one.home, one.level) == (self.home, from);
            let is_moved = |id| is_from && self.map.contains_key(&id);
            if let Some(staying) = one.retaining(|id| !is_moved(id)) {
                let record = read_scene_file(&staying.record).map_err(|error| error.to_string())?;
                let renamed = remap_record(&record, &self.map);
                away.push(match renamed == record {
                    true => staying,
                    false => {
                        is_changed = true;
                        let record = write_scene_file(&renamed, &CompactEncoding);
                        Arc::new(Away {
                            record: record.map_err(|error| error.0)?,
                            ..Away::clone(&staying)
                        })
                    }
                });
            }
            let Some(moved) = one.retaining(is_moved) else {
                continue;
            };
            is_changed = true;
            let record = read_scene_file(&moved.record).map_err(|error| error.to_string())?;
            let record = write_scene_file(&remap_record(&record, &self.map), &CompactEncoding);
            away.push(Arc::new(Away {
                home: self.dest,
                level: self.level,
                ids: moved.ids.iter().map(|id| self.map[id]).collect(),
                record: record.map_err(|error| error.0)?,
            }));
        }
        save.away = away;
        Ok(is_changed)
    }

    /// Has the place they go to say what the one they leave said of them, and of what the game
    /// hung from them; returns whether it said anything.
    fn take_over(
        &mut self,
        draft: &mut Draft,
        level: &ZoneLevel,
        stamps: &dyn StampSource,
    ) -> Result<bool, String> {
        let from = key_of(self.home);
        let mut left = SaveRecord::clone(&draft.sheet(from));
        let moved: HashSet<PersistentId> = self.map.values().copied().collect();
        let hierarchy = hierarchy_of(&left, stamps)?;
        let drawn = &left.sheet.drawn.entities;
        let there: HashSet<PersistentId> = drawn.iter().copied().collect();
        let needs = Needs::from([self.level]);
        let marked = moved.iter().map(|id| (*id, needs.clone())).collect();
        let aboard = hierarchy.beneath(drawn, &there, &marked, &Needs::new());
        let is_going = |id: PersistentId| {
            let root = hierarchy.root_of(id).filter(|_| !there.contains(&id));
            [Some(id), root]
                .into_iter()
                .flatten()
                .any(|id| moved.contains(&id) || aboard.contains_key(&id))
        };
        let held = Whereabouts::of(draft, stamps)?;
        self.check_carried(draft, &is_going, &held)?;

        let mut portion = taken_out(&mut left, |id| is_going(id).then_some(self.root));
        let mut portion = portion.remove(&self.root).unwrap_or_default();
        let orders = std::mem::take(&mut left.sheet.orders);
        for mut order in orders {
            let is_theirs = order.parent.is_some_and(&is_going);
            order
                .placed
                .retain(|place| is_going(place.child) == is_theirs);
            let sheet = match is_theirs {
                true => &mut portion.sheet,
                false => &mut left.sheet,
            };
            if !order.placed.is_empty() {
                sheet.orders.push(order);
            }
        }
        forget_the_parent(&mut portion.sheet, self.root);
        let elsewhere = held.but(&[self.home]);
        for (save, is_theirs) in [(&mut portion, true), (&mut left, false)] {
            let untied = untie(save, |parent| is_going(parent) == is_theirs);
            for id in untied.iter().filter(|id| there.contains(id)) {
                let parent = parent_at_home(draft, *id)?;
                let is_near = |id| is_going(id) == is_theirs && !elsewhere.contains(&id);
                let is_free = |parent| is_near(parent) && !hangs_from(&save.sheet, parent, *id);
                if let Some(parent) = parent.filter(|it| named_by(it).is_some_and(is_free)) {
                    give(
                        &mut save.sheet.drawn,
                        *id,
                        vec![(PARENT.to_owned(), parent)],
                    );
                }
            }
            self.untied.extend(untied);
        }
        let is_said = portion != SaveRecord::default();
        let is_named = self.settle_names(draft, level, (&left, &portion), &held, &is_going);
        if left != *draft.sheet(from) {
            draft.set(from, left);
        }
        if !is_said && !is_named {
            return Ok(false);
        }
        if self.is_new {
            // In the encoding of the one they leave.
            let sheet = draft.save.sheet(from).cloned();
            let sheet = sheet.ok_or("the save lacks a sheet")?;
            draft.save.set_sheet(key_of(self.dest), sheet);
        }
        let mut save = SaveRecord::clone(&draft.sheet(key_of(self.dest)));
        save.level = Some(self.level);
        put_back(&mut save, portion);
        // One that was carried there is home, whoever brought it.
        let drawn: HashSet<PersistentId> = save.sheet.drawn.entities.iter().copied().collect();
        save.sheet.erased.retain(|id| !drawn.contains(id));
        draft.set(key_of(self.dest), save);
        Ok(true)
    }

    /// Checks that no traveller hangs from one going to a zone that is not open: it would fall
    /// asleep there.
    ///
    /// # Errors
    ///
    /// One does.
    fn check_carried(
        &self,
        draft: &Draft,
        is_going: &impl Fn(PersistentId) -> bool,
        held: &Whereabouts,
    ) -> Result<(), String> {
        let mut zones = draft.save.zones.iter();
        let is_open = |saved: &SavedZone| Some(saved.zone) == self.dest && saved.is_open;
        if self.is_passing || self.dest.is_none() || zones.any(is_open) {
            return Ok(());
        }
        let home = draft.sheet(key_of(self.home));
        let own = [&home.sheet.drawn, &home.sheet.added].into_iter();
        let own = own.flat_map(travellers_of).map(|(id, _)| id);
        let told = home.outlines.iter().filter(|one| one.traveller.is_some());
        let mut travellers = own.chain(told.map(|one| one.root));
        let elsewhere = held.but(&[self.home]);
        let is_theirs = |id: PersistentId| is_going(id) && !elsewhere.contains(&id);
        let outside = held.places.iter();
        let outside = outside.filter(|(key, _)| ![self.home, self.dest].map(key_of).contains(key));
        let mut hung = outside.flat_map(|(_, one)| &one.hung);
        let is_carrying = travellers.any(is_going) || hung.any(|(_, parent)| is_theirs(*parent));
        match is_carrying {
            true => Err("someone hangs from it, and its zone is not open".to_owned()),
            false => Ok(()),
        }
    }

    /// Has each sheet of `draft` list whom it names outside it, now that they go, `portion` with
    /// them and `left` staying; returns whether one names them.
    fn settle_names(
        &self,
        draft: &mut Draft,
        level: &ZoneLevel,
        (left, portion): (&SaveRecord, &SaveRecord),
        held: &Whereabouts,
        is_going: &impl Fn(PersistentId) -> bool,
    ) -> bool {
        // One carried elsewhere stays where it is.
        let elsewhere = held.but(&[self.home]);
        let outside = held.but(&[self.home, self.dest]);
        let is_arriving = |id: PersistentId| is_going(id) && !elsewhere.contains(&id);
        let is_there = |id: PersistentId| {
            !outside.contains(&id) && (elsewhere.contains(&id) || level.holds_in_place(id))
        };
        if self.is_new {
            draft.save.zones.push(SavedZone {
                zone: ZoneId::of_level(self.level),
                level: self.level,
                is_open: false,
                names: Vec::new(),
                asleep: Vec::new(),
                guests: Vec::new(),
            });
        }

        let mut home = Listed::out_of(draft, self.home);
        let mut dest = Listed::out_of(draft, self.dest);
        let known: HashMap<PersistentId, PersistentId> = home.names.iter().copied().collect();
        dest.names.retain(|(_, who)| !is_arriving(*who));
        for named in named_by_all(portion) {
            if is_arriving(named) {
                continue;
            }
            let who = known.get(&named).copied();
            if who.is_none() {
                home.asleep.push(named);
            }
            let who = who.unwrap_or(named);
            if !is_there(who) {
                dest.names.push((named, who));
            }
        }
        // Those the level names, carried away.
        for named in referenced(level.whole()) {
            let who = known.get(&named).copied().unwrap_or(named);
            if outside.contains(&who) {
                dest.names.push((named, who));
            }
        }
        let named = named_by_all(left).into_iter();
        let named = named.filter(|id| is_arriving(*id));
        home.names.extend(named.map(|id| (id, id)));
        home.asleep.retain(|id| !is_arriving(*id));
        let (guests, staying) = home.guests.iter().partition(|id| is_going(**id));
        home.guests = staying;
        dest.guests.extend::<Vec<_>>(guests);
        if self.home.is_none() {
            // The game lists none of its own.
            let away = draft.save.away.iter().flat_map(|away| &away.ids);
            let away: HashSet<PersistentId> = away.copied().collect();
            let own = held.places.get(&key_of(None)).into_iter();
            let own = own.flat_map(|one| &one.made).copied();
            dest.guests
                .extend(own.filter(|id| away.contains(id) && is_going(*id)));
        }
        home.back_into(draft, self.home);
        dest.back_into(draft, self.dest);

        let zones = draft.save.zones.iter();
        let names = zones
            .flat_map(|saved| &saved.names)
            .chain(&draft.save.names);
        let named: BTreeSet<PersistentId> = names.map(|(_, who)| *who).collect();
        for (key, one) in &held.places {
            let SheetKey::Zone(zone) = *key else { continue };
            let mut place = Listed::out_of(draft, Some(zone));
            let is_its = |id: &PersistentId| one.made.contains(id) && *key != key_of(self.home);
            place.asleep.extend(named.iter().copied().filter(is_its));
            place.back_into(draft, Some(zone));
        }
        let named = named.into_iter().filter(|who| is_arriving(*who));
        let named: Vec<PersistentId> = named.collect();
        let is_named = !named.is_empty();
        let mut dest = Listed::out_of(draft, self.dest);
        dest.asleep.extend(named);
        dest.back_into(draft, self.dest);
        if self.is_new && !is_named && *portion == SaveRecord::default() {
            draft.save.zones.pop();
        }
        is_named
    }
}

/// Returns `save` with each entity it names called as `map` says.
fn renamed(save: &SaveRecord, map: &Ids) -> SaveRecord {
    let to = |id: PersistentId| map.get(&id).copied().unwrap_or(id);
    let mut save = save.clone();
    save.sheet = remap_sheet(&save.sheet, map);
    for imprint in &mut save.imprints {
        imprint.root = to(imprint.root);
        imprint.sheet = remap_sheet(&imprint.sheet, map);
    }
    for outline in &mut save.outlines {
        outline.root = to(outline.root);
        outline.bearers.iter_mut().for_each(|id| *id = to(*id));
    }
    save
}

/// Has those `save` hangs from one `is_near` refuses hang from no one it says; returns them.
///
/// Each is where its level has it: a child is of the zone of its parent.
fn untie(save: &mut SaveRecord, is_near: impl Fn(PersistentId) -> bool) -> BTreeSet<PersistentId> {
    let mut all = BTreeSet::new();
    let imprints = save.imprints.iter_mut().map(|imprint| &mut imprint.sheet);
    for sheet in imprints.chain([&mut save.sheet]) {
        let drawn = components_of(&sheet.drawn).into_iter();
        let drawn = drawn.filter_map(|(id, held)| Some((id, named_by(component(&held, PARENT)?)?)));
        let hung = sheet.parents().chain(drawn);
        let untied = hung.filter(|(_, parent)| !is_near(*parent));
        let untied: BTreeSet<PersistentId> = untied.map(|(id, _)| id).collect();
        if !untied.is_empty() {
            retain(sheet, |id, name| name != PARENT || !untied.contains(&id));
            all.extend(untied);
        }
    }
    all
}

/// Returns whether `id` is `above`, or hangs from it at any depth among those `sheet` draws.
fn hangs_from(sheet: &Sheet, id: PersistentId, above: PersistentId) -> bool {
    let drawn = components_of(&sheet.drawn);
    let parent = |id: &PersistentId| named_by(component(drawn.get(id)?, PARENT)?);
    let mut met = HashSet::new();
    let mut up = std::iter::successors(Some(id), parent);
    // A loop of parents comes back to one met, and stops.
    up.by_ref()
        .take_while(|one| met.insert(*one))
        .any(|one| one == above)
}

/// Returns whom the level of `id`, away from it, hung it from.
fn parent_at_home(draft: &Draft, id: PersistentId) -> Result<Option<SharedRecord>, String> {
    let mut away = draft.save.away.iter();
    let Some(away) = away.find(|away| away.ids.contains(&id)) else {
        return Ok(None);
    };
    let record = read_scene_file(&away.record).map_err(|error| error.to_string())?;
    let held = components_of(&record);
    let parent = held.get(&id).and_then(|held| component(held, PARENT));
    Ok(parent.cloned())
}

/// Returns every entity the values of `save` name, those of its imprints too.
fn named_by_all(save: &SaveRecord) -> HashSet<PersistentId> {
    let imprints = save.imprints.iter().map(|imprint| &imprint.sheet);
    imprints.chain([&save.sheet]).flat_map(named_in).collect()
}
