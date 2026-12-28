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

//! The stale stamps filed on a frame, and read off it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;
use khora_core::event::Supersedes;

use super::super::super::apply::LoadFailure;
use super::super::super::reconcile::{Reconciliation, Slots};
use super::super::super::scene_record::SceneRecord;
use super::super::laying::one_imprint;
use super::super::rekey::slots;
use super::super::revisions::reached_from;
use super::super::{expand, expand_reporting, Stack, StampSource};
use super::prepared::{Following, PreparedFollow};
use super::underway::Underway;

/// The stale stamps a world's imprints are to follow, filed to be read off the frame.
#[derive(Clone)]
pub struct FollowRequest {
    pub(in crate::scene::stamp) underway: Arc<Underway>,
    /// Where the files are read from.
    pub(in crate::scene::stamp) library: Arc<dyn StampSource + Send + Sync>,
    /// The revision of every stamp the world's imprints use.
    pub(in crate::scene::stamp) held: HashMap<AssetUUID, Arc<SceneRecord>>,
    /// The stale ones, each with the changes counted so far.
    pub(in crate::scene::stamp) stale: Vec<(AssetUUID, u64)>,
}

impl std::fmt::Debug for FollowRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FollowRequest")
            .field("stale", &self.stale)
            .finish_non_exhaustive()
    }
}

impl FollowRequest {
    /// Reads the stamps' files, and makes what brings each imprint to them. Runs on any thread.
    ///
    /// A stamp that cannot be followed (unreadable, holding itself, naming an unknown
    /// component) is set aside with its reason, the others follow.
    pub fn prepare(self) -> PreparedFollow {
        let mut read = HashMap::new();
        let mut set_aside: BTreeMap<AssetUUID, String> = BTreeMap::new();
        for (id, _) in &self.stale {
            match self.library.stamp_now(*id) {
                Ok(record) => {
                    read.insert(*id, Arc::new(record));
                }
                Err(reason) => {
                    set_aside.insert(*id, reason);
                }
            }
        }
        // One set aside is read as it was laid from then on, which may let
        // another follow, or keep it from following: tried again until all agree.
        let imprints = loop {
            match self.imprints_with(&read) {
                Ok(imprints) => break imprints,
                Err(refused) => {
                    for (id, reason) in refused {
                        read.remove(&id);
                        set_aside.insert(id, reason);
                    }
                }
            }
        };
        let changes: HashMap<AssetUUID, u64> = self.stale.iter().copied().collect();
        let changed = self.changed_in(&read);
        PreparedFollow {
            changed,
            read: read
                .into_iter()
                .map(|(id, record)| (id, changes[&id], record))
                .collect(),
            refused: set_aside.into_iter().collect(),
            imprints,
            underway: self.underway,
        }
    }

    /// Returns this follow with every stamp set aside for `reason`: reading them failed as a whole.
    pub fn refuse(self, reason: &str) -> PreparedFollow {
        let refused = self.stale.iter().map(|(id, _)| (*id, reason.to_owned()));
        PreparedFollow {
            changed: HashSet::new(),
            read: Vec::new(),
            refused: refused.collect(),
            imprints: BTreeMap::new(),
            underway: self.underway,
        }
    }

    /// Returns the stamps of `read` that are not as they were laid.
    fn changed_in(&self, read: &HashMap<AssetUUID, Arc<SceneRecord>>) -> HashSet<AssetUUID> {
        read.iter()
            .filter(|(id, record)| self.held.get(*id) != Some(*record))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Returns what brings an imprint of each outermost stamp to the files `read`.
    ///
    /// # Errors
    /// The stamps to set aside, each with its reason: the innermost of those that fail.
    fn imprints_with(
        &self,
        read: &HashMap<AssetUUID, Arc<SceneRecord>>,
    ) -> Result<BTreeMap<AssetUUID, Following>, Vec<(AssetUUID, String)>> {
        let now = AsRead {
            read,
            request: self,
        };
        let mut ids: Vec<AssetUUID> = read.keys().copied().collect();
        ids.sort();
        let failing: Vec<(AssetUUID, String)> = ids
            .into_iter()
            .filter_map(|id| Some((id, self.whole(id, &now).err()?.message)))
            .collect();
        if !failing.is_empty() {
            let among: HashSet<AssetUUID> = failing.iter().map(|(id, _)| *id).collect();
            let innermost: Vec<_> = failing
                .iter()
                .filter(|(id, _)| {
                    let within = reached_from([*id], |id| now.record(id));
                    within
                        .iter()
                        .all(|other| other == id || !among.contains(other))
                })
                .cloned()
                .collect();
            // Stamps holding each other have no innermost one: none can follow.
            return Err(match innermost.is_empty() {
                true => failing,
                false => innermost,
            });
        }

        let changed = self.changed_in(read);
        let mut imprints = BTreeMap::new();
        for stamp in &self.underway.world.outermost {
            let mut within = reached_from([*stamp], |id| self.held.get(&id).cloned());
            within.extend(reached_from([*stamp], |id| now.record(id)));
            let mut concerned: Vec<AssetUUID> = within
                .into_iter()
                .filter(|id| changed.contains(id))
                .collect();
            if concerned.is_empty() {
                continue;
            }
            match self.following(*stamp, &now) {
                Ok(following) => imprints.insert(*stamp, following),
                Err(failure) => {
                    concerned.sort();
                    let refused = concerned.into_iter();
                    return Err(refused.map(|id| (id, failure.message.clone())).collect());
                }
            };
        }
        Ok(imprints)
    }

    /// Reads an imprint of `stamp` whole from `stamps`, as this build reads it.
    fn whole(&self, stamp: AssetUUID, stamps: &dyn StampSource) -> Result<(), LoadFailure> {
        let laid = expand(&one_imprint(PersistentId::random_authored(), stamp), stamps)?;
        Reconciliation::between(&laid, &laid, &self.underway.world.catalog).map(|_| ())
    }

    /// Returns what brings an imprint of `stamp` from the revisions held to `now`.
    fn following(&self, stamp: AssetUUID, now: &AsRead<'_>) -> Result<Following, LoadFailure> {
        let laid = PersistentId::random_authored();
        let (from, known) = expand_reporting(&one_imprint(laid, stamp), &AsHeld(self))?;
        let (to, mut said) = expand_reporting(&one_imprint(laid, stamp), now)?;
        // What the stamps disagreed on among themselves before was said already.
        said.retain(|entry| !known.contains(entry));
        let mut members = Slots::default();
        slots(stamp, laid, &AsHeld(self), &mut Stack::new(), &mut members)?;
        slots(stamp, laid, now, &mut Stack::new(), &mut members)?;
        let mut reconciliation = Reconciliation::between(&from, &to, &self.underway.world.catalog)?;
        reconciliation.say(said);
        Ok(Following {
            reconciliation,
            nested: members.nested(laid),
            slots: members,
            laid,
        })
    }
}

impl Supersedes for FollowRequest {}

/// The stamps as the world's imprints were laid from them.
struct AsHeld<'r>(&'r FollowRequest);

impl StampSource for AsHeld<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let held = self.0.held.get(&id);
        held.map(|record| SceneRecord::clone(record))
            .ok_or_else(|| "no imprint was laid from it".to_owned())
    }
}

/// The stamps as a follow leaves them: those it read, the others as they were laid.
struct AsRead<'r> {
    read: &'r HashMap<AssetUUID, Arc<SceneRecord>>,
    request: &'r FollowRequest,
}

impl AsRead<'_> {
    fn record(&self, id: AssetUUID) -> Option<Arc<SceneRecord>> {
        let known = self.read.get(&id).or_else(|| self.request.held.get(&id));
        known.cloned().or_else(|| self.stamp(id).ok().map(Arc::new))
    }
}

impl StampSource for AsRead<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if let Some(known) = self.read.get(&id).or_else(|| self.request.held.get(&id)) {
            return Ok(SceneRecord::clone(known));
        }
        // One no imprint used: held from now on, as when any imprint is laid.
        let revisions = &self.request.underway.revisions;
        revisions.as_laid(id, || self.request.library.stamp_now(id))
    }
}
