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

//! Laying a sheet over a level as it stands today, those it draws that came from another level
//! caught up with theirs.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use khora_core::ecs::{PersistentId, ZoneId};

use super::rejoined::rejoined;
use super::{renew, Away, LevelsToday};
use crate::ecs::{EntityDirectory, Fates};
use crate::scene::dormant::dormant_in;
use crate::scene::entity_refs::{named_outside, refers_outside};
use crate::scene::load::pages::{component, components_of, owned, Components, Pages};
use crate::scene::record::SharedRecord;
use crate::scene::record::{ReportEntry, ReportKind};
use crate::scene::save::sheet_without;
use crate::scene::sheet::{about, named_by, refuse, same_components, Sheet, PARENT};
use crate::scene::stamp::{remap_record, MEMBER};
use crate::scene::zone::{joined, kept, ZoneLevel};
use crate::scene::{LoadFailure, SceneRecord};

/// A place of a game being read: the game itself, or one of its zones.
pub(in crate::scene) struct Place<'p> {
    /// The zone; `None` for the game itself.
    pub(in crate::scene) zone: Option<ZoneId>,
    /// What its level holds that is of the place.
    pub(in crate::scene) below: &'p SceneRecord,
    /// What was done in it, its imprints expanded.
    pub(in crate::scene) sheet: Sheet,
    /// Whom the sheet names outside the place: what it calls each, and who that is.
    pub(in crate::scene) names: &'p BTreeMap<PersistentId, PersistentId>,
}

impl Place<'_> {
    /// Returns the place with its sheet laid over its level, those of `away` it draws caught up
    /// with what `levels` say of them today.
    ///
    /// What a level hangs today from one it draws comes with that one, unless `directory` knows
    /// it elsewhere, or that the sheet of its own place says where it is.
    ///
    /// # Errors
    ///
    /// The sheet does not read. The level of a guest that does not is reported.
    pub(in crate::scene) fn read(
        self,
        away: &[Arc<Away>],
        levels: &mut LevelsToday<'_>,
        directory: &EntityDirectory,
    ) -> Result<PlaceRead, LoadFailure> {
        let mut sheet = self.sheet;
        let names = self.names.iter().filter(|(name, one)| name != one);
        let mut guests = Guests {
            away,
            directory,
            called: names.map(|(name, one)| (*one, *name)).collect(),
            own: self.below.entities.iter().copied().collect(),
            dormant: dormant_in(&sheet.drawn),
            drawn: std::mem::take(&mut sheet.drawn),
            report: Vec::new(),
            caught_up: Vec::new(),
            newcomers: HashSet::new(),
        };
        // Those of one level at once, whenever each left: one may hang from another.
        let mut met = HashSet::new();
        for one in away.iter().filter(|one| met.insert((one.home, one.level))) {
            let same = away.iter().map(|away| &**away);
            let same = same.filter(|away| (away.home, away.level) == (one.home, one.level));
            guests.catch_up(&same.collect::<Vec<_>>(), levels);
        }
        sheet.drawn = guests.drawn;

        // One that left stays away, though its level brings it again since the sheet was taken.
        let gone = away.iter().filter(|away| away.home == self.zone);
        let gone: HashSet<_> = gone.flat_map(|away| &away.ids).copied().collect();
        let drawn: HashSet<_> = sheet.drawn.entities.iter().copied().collect();
        let mut below = Cow::Borrowed(self.below);
        if gone.iter().any(|id| drawn.contains(id)) {
            below = Cow::Owned(kept(self.below, |id| {
                !(gone.contains(&id) && drawn.contains(&id))
            }));
        }
        let fates = sheet.fates();
        let left = below.entities.iter().filter(|id| gone.contains(id));
        sheet
            .erased
            .extend(left.filter(|id| !fates.erased.contains(id)));

        let (record, merging) = sheet.read_over(&below, &named_outside(&below))?;
        let mut report = guests.report;
        report.extend(merging);
        let mut waiting = waiting(&below, &record, &gone, &fates);
        waiting.retain(|id| !directory.has_awake(*id));
        Ok(PlaceRead {
            waiting,
            record,
            report,
            caught_up: guests.caught_up,
            newcomers: guests.newcomers,
        })
    }
}

/// A place read: what it holds, and what was found on the way.
pub(in crate::scene) struct PlaceRead {
    pub(in crate::scene) record: SceneRecord,
    pub(in crate::scene) report: Vec<ReportEntry>,
    /// Those caught up, as their levels have them today.
    pub(in crate::scene) caught_up: Vec<Arc<Away>>,
    /// Those their levels hang from one caught up since: the place holds them for the first time.
    pub(in crate::scene) newcomers: HashSet<PersistentId>,
    /// Those of its level that hang there from one gone elsewhere: they are to come to it.
    pub(in crate::scene) waiting: Vec<PersistentId>,
}

/// Those a sheet draws, being caught up with the levels they came from.
struct Guests<'g> {
    /// Everyone away from the level they came from.
    away: &'g [Arc<Away>],
    directory: &'g EntityDirectory,
    /// What the sheet calls those outside it, by who they are.
    called: HashMap<PersistentId, PersistentId>,
    /// Those the level of the place holds.
    own: HashSet<PersistentId>,
    drawn: SceneRecord,
    /// Those drawn that sleep for lack of a stamp.
    dormant: HashSet<PersistentId>,
    report: Vec<ReportEntry>,
    caught_up: Vec<Arc<Away>>,
    newcomers: HashSet<PersistentId>,
}

impl Guests<'_> {
    /// Catches up those of `away`, all of one level, that are drawn; one it lacks today stays
    /// as drawn.
    fn catch_up(&mut self, away: &[&Away], levels: &mut LevelsToday<'_>) {
        let is_away = |id: &&PersistentId| away.iter().any(|away| away.ids.contains(id));
        let here = self.drawn.entities.iter().filter(is_away);
        let mut here: Vec<PersistentId> = here.copied().collect();
        // One dormant catches up once it is whole again.
        here.retain(|id| !self.dormant.contains(id));
        if here.is_empty() {
            return;
        }
        if let Err(reason) = self.merge(away, &here, levels) {
            let reason = format!("its level {}: {reason}", away[0].level);
            let left = |id: &PersistentId| {
                let reason = reason.clone();
                about(*id, None, ReportKind::NotLoaded { reason })
            };
            self.report.extend(here.iter().map(left));
        }
    }

    /// Lays what the game did of `here`, some of `away`, over what their level holds today.
    ///
    /// # Errors
    ///
    /// Why it cannot be told; nothing changed then.
    fn merge(
        &mut self,
        away: &[&Away],
        here: &[PersistentId],
        levels: &mut LevelsToday<'_>,
    ) -> Result<(), String> {
        let (home, level) = (away[0].home, away[0].level);
        let read = levels.of(home, level);
        let read = read.map_err(|failure| failure.message)?;
        let here: HashSet<PersistentId> = here.iter().copied().collect();
        let mut before = HashSet::new();
        let mut there = HashSet::new();
        let mut parts = Vec::new();
        for away in away {
            let held = away.read(levels)?;
            let of_it = held.entities.iter().copied();
            let of_it = of_it.filter(|id| away.ids.contains(id) && here.contains(id));
            let of_it = of_it.filter(|id| read.level.holds(*id) && !there.contains(id));
            let of_it: HashSet<PersistentId> = of_it.collect();
            parts.push(kept(&held, |id| of_it.contains(&id)));
            there.extend(of_it);
            before.extend(held.entities);
        }

        let today = read
            .level
            .beneath(&there, |id| self.is_to_come(id, home, &before, &read.level));
        let was = tied_within(&joined(parts), None);
        let today = tied_within(&today, Some(&was));
        // One the level named that is no more: the game did not have it name no one.
        let fates = self.directory.fates(home);
        let is_dead = |id: &PersistentId| {
            let lives = |fates: &Fates| !fates.erased.contains(id);
            let is_home = read.level.holds_in_place(*id) && fates.is_some_and(lives);
            !is_home && !self.directory.knows(*id)
        };
        let nobody = named_outside(&was).into_iter().filter(is_dead);
        let nobody = nobody.map(|id| self.called.get(&id).copied().unwrap_or(id));
        let nobody: HashSet<PersistentId> = nobody.collect();
        let (was, today) = (self.as_called(&was), self.as_called(&today));
        if is_same(&was, &today, away.len() == 1) {
            return Ok(());
        }
        let now = kept(&self.drawn, |id| there.contains(&id));
        let sheet = sheet_without(&was, &now, &nobody).map_err(|error| error.to_string())?;
        let merged = sheet.read_over(&today, &named_outside(&today));
        let (merged, said) = merged.map_err(|failure| failure.message)?;
        let brought: HashSet<_> = merged.entities.iter().copied().collect();
        // Without one that stayed elsewhere: it may come yet.
        let is_noted = |id| before.contains(&id) || brought.contains(&id);
        let ids = brought.iter().copied();
        let caught = Away::of(&read.level, read.id, ids, is_noted, levels.stamps);
        let caught = caught.map_err(|error| error.to_string())?;

        self.report.extend(said);
        self.newcomers.extend(brought.difference(&there));
        let (drawn, undone) = rejoined(&self.drawn, &merged);
        self.drawn = drawn;
        let undone: Vec<_> = undone.into_iter().map(|id| (id, PARENT)).collect();
        refuse(&mut self.report, &undone);
        if let Some(caught) = &caught {
            renew(&mut self.caught_up, caught);
        }
        Ok(())
    }

    /// Returns whether `id`, which `level`, that of `home`, hangs today from one drawn here, comes
    /// with that one; `before` are those that hung from it as it left, there or dead since.
    fn is_to_come(
        &self,
        id: PersistentId,
        home: Option<ZoneId>,
        before: &HashSet<PersistentId>,
        level: &ZoneLevel,
    ) -> bool {
        if self.own.contains(&id) || self.drawn.entities.contains(&id) {
            return false;
        }
        let has_left = before.contains(&id) || self.away.iter().any(|away| away.ids.contains(&id));
        if self.directory.is_waiting(id) {
            // One that left waits for its own stamp, that was missing.
            return !has_left;
        }
        let is_known = has_left || self.directory.has_awake(id);
        // What its place holds is told by its sheet: with none, it is open, and has it or had.
        let fates = self.directory.fates(home);
        let is_free = |fates: &Fates| !fates.settle(id);
        !is_known && (!level.holds_in_place(id) || fates.is_some_and(is_free))
    }

    /// Returns `record`, of a level, naming those outside it as the sheet calls them.
    fn as_called(&self, record: &SceneRecord) -> SceneRecord {
        let outside = named_outside(record).into_iter();
        let called = outside.filter_map(|id| Some((id, *self.called.get(&id)?)));
        remap_record(record, &called.collect())
    }
}

/// Returns those `below` holds that `record`, a sheet laid over it, dropped for they hang from
/// one of `gone`; `fates` is what that sheet did.
fn waiting(
    below: &SceneRecord,
    record: &SceneRecord,
    gone: &HashSet<PersistentId>,
    fates: &Fates,
) -> Vec<PersistentId> {
    if gone.is_empty() {
        return Vec::new();
    }
    let present: HashSet<PersistentId> = record.entities.iter().copied().collect();
    let held = components_of(below);
    let is_to_wait = |id: &&PersistentId| {
        let is_dropped =
            |id: PersistentId| !present.contains(&id) && !gone.contains(&id) && !fates.settle(id);
        let mut at = **id;
        let mut met = HashSet::new();
        while is_dropped(at) && met.insert(at) {
            let parent = held.get(&at).and_then(|held| component(held, PARENT));
            let Some(parent) = parent.and_then(|it| named_by(it)) else {
                return false;
            };
            at = parent;
        }
        is_dropped(**id) && gone.contains(&at)
    };
    below.entities.iter().filter(is_to_wait).copied().collect()
}

/// Returns `record` without the ties to entities it does not list: they are not its level's to
/// say, but the game's.
///
/// One of `former` keeps the parent it has there in the place of one not listed.
fn tied_within(record: &SceneRecord, former: Option<&SceneRecord>) -> SceneRecord {
    let within: HashSet<PersistentId> = record.entities.iter().copied().collect();
    let former = former.map(components_of).unwrap_or_default();
    let parent_of = |id| {
        let held: &Components<'_> = former.get(id)?;
        held.iter().find(|(name, _)| *name == PARENT)
    };
    let components = components_of(record);
    let mut pages = Pages::default();
    for id in &record.entities {
        let held = components.get(id).map(owned).unwrap_or_default();
        let is_strange = |(name, value): &(String, SharedRecord)| {
            (name == PARENT || name == MEMBER) && refers_outside(value, &within)
        };
        let (strange, mut held): (Vec<_>, Vec<_>) = held.into_iter().partition(is_strange);
        if strange.iter().any(|(name, _)| name == PARENT) {
            let parent = parent_of(id);
            held.extend(parent.map(|(name, parent)| ((*name).to_owned(), (*parent).clone())));
        }
        pages.push(*id, held);
    }
    SceneRecord {
        entities: record.entities.clone(),
        pages: pages.pages,
        declared: record.declared.clone(),
        imprints: Vec::new(),
    }
}

/// Returns whether `a` and `b` hold the same entities, with the same components, in one order
/// when `is_ordered`.
fn is_same(a: &SceneRecord, b: &SceneRecord, is_ordered: bool) -> bool {
    if a.entities.len() != b.entities.len() || (is_ordered && a.entities != b.entities) {
        return false;
    }
    let sides = [a, b].map(|side| {
        let held = components_of(side);
        let entities = side.entities.iter();
        let held = entities.map(|id| (*id, held.get(id).map(owned).unwrap_or_default()));
        held.collect::<HashMap<_, _>>()
    });
    let [a, b] = &sides;
    let is_same = |(id, held): (&PersistentId, &Vec<_>)| {
        let other = b.get(id);
        other.is_some_and(|other| same_components(held, other))
    };
    a.iter().all(is_same)
}
