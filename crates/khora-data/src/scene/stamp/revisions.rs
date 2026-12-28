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

//! The stamps a world's imprints were laid from, one revision of each.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use khora_core::asset::AssetUUID;
use khora_core::sync::LockExt;

use super::super::scene_record::SceneRecord;
use super::follow::{FiledFor, FollowRequest, Underway};
use super::membership::imprints;
use super::{HeldStamps, StampSource};
use crate::ecs::{SemanticDomain, World};

/// The revision of each stamp the running world's imprints were laid from.
///
/// One revision per stamp: whoever reads a stamp to lay, save or inspect an
/// imprint gets this one, until the imprints follow the stamp's file. A
/// `Runtime` resource, shared as an `Arc`. Its lock is a leaf: never held
/// while a stamp is read.
#[derive(Debug, Default)]
pub struct StampRevisions {
    state: Mutex<State>,
    /// Moves when a revision held is replaced, restored or dropped.
    generation: Arc<AtomicU64>,
}

impl StampRevisions {
    /// Returns revisions holding no stamp.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the stamp `id` as the world's imprints were laid from it, `read` when none was.
    ///
    /// What `read` gives is held from then on.
    ///
    /// # Errors
    /// What `read` returns; nothing is then held.
    pub fn as_laid(
        &self,
        id: AssetUUID,
        read: impl FnOnce() -> Result<SceneRecord, String>,
    ) -> Result<SceneRecord, String> {
        let era = {
            let mut state = self.lock();
            if let Some(held) = state.held.get(&id) {
                let record = Arc::clone(&held.record);
                drop(state);
                return Ok(SceneRecord::clone(&record));
            }
            state.reading.entry(id).or_default().readers += 1;
            state.era
        };
        let read = read();

        let mut state = self.lock();
        // Forgotten meanwhile: another project's stamps are being read now.
        if state.era != era {
            return read;
        }
        let mut changed = false;
        if let Some(reading) = state.reading.get_mut(&id) {
            changed = reading.changed;
            reading.readers -= 1;
            if reading.readers == 0 {
                state.reading.remove(&id);
            }
        }
        // Another thread read it first: one revision for both.
        if let Some(held) = state.held.get(&id) {
            let record = Arc::clone(&held.record);
            drop(state);
            return Ok(SceneRecord::clone(&record));
        }
        let record = read?;
        let held = Held {
            record: Arc::new(record.clone()),
            stale: changed,
            ..Held::default()
        };
        state.held.insert(id, held);
        Ok(record)
    }

    /// Returns every stamp a revision is held of, or being read of, sorted.
    pub fn known(&self) -> Vec<AssetUUID> {
        let state = self.lock();
        let known = state.held.keys().chain(state.reading.keys());
        let known: BTreeSet<AssetUUID> = known.copied().collect();
        known.into_iter().collect()
    }

    /// Returns whether a revision of the stamp `id` is held.
    pub fn holds(&self, id: AssetUUID) -> bool {
        self.lock().held.contains_key(&id)
    }

    /// Returns a number that moves when a held revision is replaced, restored or dropped.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Notes that the files of `changed` changed: those held are stale until a follow reads them.
    ///
    /// A stamp whose follow was refused is tried again, whichever asset changed:
    /// what it lacked may be there now.
    pub fn note_changed(&self, changed: impl IntoIterator<Item = AssetUUID>) {
        let mut changed = changed.into_iter().peekable();
        if changed.peek().is_none() {
            return;
        }
        let mut state = self.lock();
        for id in changed {
            if let Some(held) = state.held.get_mut(&id) {
                held.changes += 1;
                held.stale = true;
            }
            if let Some(reading) = state.reading.get_mut(&id) {
                reading.changed = true;
            }
        }
        state.retry_refused();
    }

    /// Tries every refused follow again: what it lacked may be there now.
    pub fn retry_refused(&self) {
        self.lock().retry_refused();
    }

    /// Returns whether a held revision is stale: its file changed since.
    pub fn is_stale(&self, id: AssetUUID) -> bool {
        self.lock().held.get(&id).is_some_and(|held| held.stale)
    }

    /// Holds `stamps` in place of what was held of each, stale until a follow reads their files.
    pub fn restore(&self, stamps: Vec<(AssetUUID, SceneRecord)>) {
        if stamps.is_empty() {
            return;
        }
        let mut state = self.lock();
        for (id, record) in stamps {
            let held = state.held.entry(id).or_default();
            *held = Held {
                record: Arc::new(record),
                changes: held.changes + 1,
                stale: true,
                refusal: None,
            };
        }
        self.move_on();
    }

    /// Returns the revisions held now, to hold them again if the world goes back to this moment.
    pub fn held_now(&self) -> HeldStamps {
        HeldStamps(self.all_held())
    }

    /// Holds again the revisions `then` held, each replaced since stale until a follow reads its file.
    ///
    /// Whatever was read against the revisions meanwhile is out of date: the generation moves.
    pub fn put_back(&self, then: &HeldStamps) {
        let mut state = self.lock();
        for (id, record) in &then.0 {
            let held = state.held.entry(*id).or_default();
            if !Arc::ptr_eq(&held.record, record) {
                *held = Held {
                    record: Arc::clone(record),
                    changes: held.changes + 1,
                    stale: true,
                    refusal: None,
                };
            }
        }
        self.move_on();
    }

    /// Forgets every revision: another project's stamps are read from now on.
    pub fn clear(&self) {
        let mut state = self.lock();
        state.held.clear();
        state.reading.clear();
        state.era += 1;
        self.move_on();
    }

    /// Returns a number that moves when every revision is forgotten.
    ///
    /// A source of the project open before must hold nothing from then on.
    pub fn era(&self) -> u64 {
        self.lock().era
    }

    /// Returns why each stamp whose imprints could not follow its file did not, by stamp.
    pub fn refusals(&self) -> Vec<(AssetUUID, String)> {
        let state = self.lock();
        let mut refusals: Vec<(AssetUUID, String)> = state
            .held
            .iter()
            .filter_map(|(id, held)| Some((*id, held.refusal.as_ref()?.reason.clone())))
            .collect();
        refusals.sort();
        refusals
    }

    /// Drops the stale revisions no imprint of `world` uses, and returns the follow the others ask for.
    ///
    /// `library` is where the files are read from, off the frame. `None` when nothing
    /// used is stale, or while a follow filed before is under way. A revision whose
    /// file did not change stays held, used or not: a load may have just read it.
    pub fn file_follow(
        self: &Arc<Self>,
        world: &World,
        library: Arc<dyn StampSource + Send + Sync>,
    ) -> Option<FollowRequest> {
        // The imprints live in the spatial domain: its epoch still, they are the same.
        // One moved in the tick under way may move again without its epoch showing it.
        let epoch = world.domain_epoch(SemanticDomain::Spatial);
        let seen = (epoch != world.current_tick().0).then(|| (world.instance_id(), epoch));
        {
            let mut state = self.lock();
            if state.is_following || !state.held.values().any(|held| held.stale) {
                return None;
            }
            let is_asked = state.held.values().any(Held::is_to_follow);
            let before = std::mem::replace(&mut state.seen, seen);
            if seen.is_some() && before == seen && !is_asked {
                return None;
            }
        }
        let live: HashSet<AssetUUID> = imprints(world).map(|(_, stamp)| stamp).collect();

        let mut state = self.lock();
        let used = state.reached_from(live.iter().copied());
        let before = state.held.len();
        state
            .held
            .retain(|id, held| !held.stale || used.contains(id));
        if state.held.len() != before {
            self.move_on();
        }
        let mut stale: Vec<(AssetUUID, u64)> = state
            .held
            .iter()
            .filter(|(_, held)| held.is_to_follow())
            .map(|(id, held)| (*id, held.changes))
            .collect();
        if stale.is_empty() {
            return None;
        }
        stale.sort();
        state.is_following = true;
        let held = used
            .iter()
            .filter_map(|id| Some((*id, Arc::clone(&state.held.get(id)?.record))))
            .collect();
        let (generation, noted) = (self.generation(), state.noted);
        drop(state);
        let known = self.known_whole(live);
        Some(FollowRequest {
            underway: Arc::new(Underway {
                revisions: Arc::clone(self),
                generation,
                noted,
                world: FiledFor::of(world, |stamp| known.contains(&stamp)),
            }),
            library,
            held,
            stale,
        })
    }

    /// Returns every revision held, by stamp.
    pub(super) fn all_held(&self) -> HashMap<AssetUUID, Arc<SceneRecord>> {
        let state = self.lock();
        let held = state.held.iter();
        held.map(|(id, held)| (*id, Arc::clone(&held.record)))
            .collect()
    }

    /// Returns the revision held of the stamp `id`, if any.
    pub(super) fn held(&self, id: AssetUUID) -> Option<Arc<SceneRecord>> {
        let state = self.lock();
        state.held.get(&id).map(|held| Arc::clone(&held.record))
    }

    /// Returns those of `stamps` whose revision is held, and that of every stamp nested in them.
    ///
    /// An imprint of another (its stamp did not read when the scene was saved, so it was
    /// written whole) stands on no revision: nothing says what in it its file changed.
    pub(super) fn known_whole(
        &self,
        stamps: impl IntoIterator<Item = AssetUUID>,
    ) -> HashSet<AssetUUID> {
        let state = self.lock();
        let is_known = |stamp: &AssetUUID| {
            let reached = state.reached_from([*stamp]);
            reached.iter().all(|id| state.held.contains_key(id))
        };
        stamps.into_iter().filter(is_known).collect()
    }

    /// Returns whether an imprint of `stamp` holds one of `changed`, as the revisions stand.
    pub(super) fn reaches(&self, stamp: AssetUUID, changed: &HashSet<AssetUUID>) -> bool {
        let reached = self.lock().reached_from([stamp]);
        !reached.is_disjoint(changed)
    }

    /// Holds what a follow read in place of what it replaces, and notes why others did not follow.
    ///
    /// Each stamp read comes with the changes counted when the follow was filed: one
    /// noted since leaves it stale. `noted` counts those of every file: whichever changed
    /// since, a stamp refused is worth another try.
    pub(super) fn follow(
        &self,
        read: Vec<(AssetUUID, u64, Arc<SceneRecord>)>,
        refused: &[(AssetUUID, String)],
        noted: u64,
    ) {
        let mut state = self.lock();
        let mut replaced = false;
        for (id, changes, record) in read {
            if let Some(held) = state.held.get_mut(&id) {
                replaced |= held.record != record;
                held.record = record;
                held.stale = held.changes != changes;
                held.refusal = None;
            }
        }
        let retry = state.noted != noted;
        for (id, reason) in refused {
            if let Some(held) = state.held.get_mut(id) {
                held.refusal = Some(Refusal {
                    reason: reason.clone(),
                    retry,
                });
            }
        }
        if replaced {
            self.move_on();
        }
    }

    /// Lets another follow be filed: the one under way is over.
    pub(super) fn follow_ended(&self) {
        self.lock().is_following = false;
    }

    /// Moves the generation, the state locked: who sees it moved sees the state changed.
    fn move_on(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock_recovered()
    }
}

impl State {
    fn retry_refused(&mut self) {
        self.noted += 1;
        let refusals = self.held.values_mut();
        for refusal in refusals.filter_map(|held| held.refusal.as_mut()) {
            refusal.retry = true;
        }
    }

    /// Returns `stamps` and every stamp nested in them, by the revisions held.
    fn reached_from(&self, stamps: impl IntoIterator<Item = AssetUUID>) -> HashSet<AssetUUID> {
        reached_from(stamps, |id| {
            self.held.get(&id).map(|held| Arc::clone(&held.record))
        })
    }
}

/// Returns `stamps` and every stamp nested in them, by the records `record` gives.
pub(super) fn reached_from(
    stamps: impl IntoIterator<Item = AssetUUID>,
    record: impl Fn(AssetUUID) -> Option<Arc<SceneRecord>>,
) -> HashSet<AssetUUID> {
    let mut reached = HashSet::new();
    let mut next: Vec<AssetUUID> = stamps.into_iter().collect();
    while let Some(id) = next.pop() {
        if reached.insert(id) {
            let nested = record(id);
            let nested = nested.iter().flat_map(|record| &record.imprints);
            next.extend(nested.map(|imprint| imprint.stamp));
        }
    }
    reached
}

#[derive(Debug, Default)]
struct State {
    held: HashMap<AssetUUID, Held>,
    /// The stamps being read to be held.
    reading: HashMap<AssetUUID, Reading>,
    /// Moves when everything is forgotten: what was being read then is not held.
    era: u64,
    /// The changes noted, whatever the file.
    noted: u64,
    /// Whether a follow is under way.
    is_following: bool,
    /// The world whose imprints were last looked at, and its spatial epoch then.
    seen: Option<(u64, u64)>,
}

/// One stamp's revision.
#[derive(Debug, Default)]
struct Held {
    record: Arc<SceneRecord>,
    /// How many changes of its file were noted.
    changes: u64,
    /// Whether its file changed since it was read.
    stale: bool,
    refusal: Option<Refusal>,
}

impl Held {
    /// Returns whether a follow has its file to read: it changed, and is not refused as it stands.
    fn is_to_follow(&self) -> bool {
        self.stale && self.refusal.as_ref().is_none_or(|refusal| refusal.retry)
    }
}

/// Why the imprints could not follow a stamp's file.
#[derive(Debug)]
struct Refusal {
    reason: String,
    /// Whether anything changed since: it is worth another try.
    retry: bool,
}

/// A stamp some threads read at once, to hold what the first one reads.
#[derive(Debug, Default)]
struct Reading {
    readers: usize,
    /// Whether its file changed while it was read.
    changed: bool,
}
