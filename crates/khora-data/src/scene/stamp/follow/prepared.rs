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

//! A follow read off the frame, and its commit at a boundary.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold};
use khora_core::event::Supersedes;
use khora_core::lane::{Lease, Staged};

use super::super::super::apply::LoadFailure;
use super::super::super::reconcile::{
    are_for_the_whole_scene, Bringing, Naming, Reconciliation, Slots,
};
use super::super::super::record::{LoadReport, ReportEntry};
use super::super::super::scene_record::SceneRecord;
use super::super::membership::{imprint_of, imprints, outermost};
use super::outcome::FollowOutcome;
use super::underway::Underway;
use super::whole::followed_whole;
use crate::ecs::World;

/// A follow read off the frame, staged for a frame's boundary to commit.
pub struct PreparedFollow {
    pub(super) underway: Arc<Underway>,
    /// The stamps read, each with the changes counted when it was filed.
    pub(super) read: Vec<(AssetUUID, u64, Arc<SceneRecord>)>,
    /// Those read whose record is not the one held.
    pub(super) changed: HashSet<AssetUUID>,
    pub(super) refused: Vec<(AssetUUID, String)>,
    /// What brings the imprints of each outermost stamp concerned.
    pub(super) imprints: BTreeMap<AssetUUID, Following>,
}

impl std::fmt::Debug for PreparedFollow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedFollow")
            .field("changed", &self.changed)
            .field("refused", &self.refused)
            .finish_non_exhaustive()
    }
}

impl PreparedFollow {
    /// Returns the lease this follow holds to: the world's components and revisions as it read them.
    pub fn lease(&self) -> Lease {
        self.underway.lease()
    }

    /// Brings every imprint of `world` to the stamps read, all of them or none.
    ///
    /// Nothing is written, and the stamps stay stale, when the world laid meanwhile an
    /// imprint this follow did not read.
    pub fn commit(self, world: &mut World) -> FollowOutcome {
        if world.instance_id() != self.underway.world.id || !self.lease().holds() {
            return FollowOutcome::default();
        }
        let revisions = Arc::clone(&self.underway.revisions);
        let known = revisions.known_whole(imprints(world).map(|(_, stamp)| stamp));
        let mut roots = Vec::new();
        for (root, stamp) in outermost(world, |stamp| known.contains(&stamp)) {
            if !self.underway.world.outermost.contains(&stamp)
                && revisions.reaches(stamp, &self.changed)
            {
                return FollowOutcome::default();
            }
            let following = self.imprints.get(&stamp);
            let following = following.filter(|following| !following.reconciliation.is_empty());
            if let (Some(following), Some(id)) = (following, world.persistent_id(root)) {
                roots.push((root, id, following));
            }
        }
        // One whose holder the world destroyed is still a part of what held that one.
        let nested: HashSet<PersistentId> = roots
            .iter()
            .flat_map(|(_, root, following)| {
                let naming = Naming::under(&following.slots, following.laid, *root);
                let nested = following.nested.iter();
                nested.map(move |id| naming.there(*id))
            })
            .collect();
        roots.retain(|(_, id, _)| !nested.contains(id));

        let gained = roots.iter().map(|(.., to)| to.reconciliation.gains()).sum();
        world.ready_reservations(gained);
        let hold = world.hold_reservations();
        let written = match self.written(world, &hold, &roots) {
            Ok(written) => written,
            Err(failure) => return self.refuse_all(&failure),
        };
        for following in self.imprints.values() {
            following.reconciliation.register(world);
        }
        let mut report = LoadReport::default();
        let mut about = Vec::new();
        match written {
            Written::Apart(bringings) => {
                for (root, bringing) in bringings {
                    report.entries.extend(bringing.write(world, &hold).entries);
                    about.resize(report.entries.len(), root);
                }
            }
            Written::Whole(first, whole) => {
                let (reconciliation, bringing, said) = *whole;
                let rooted: HashMap<PersistentId, EntityId> = said
                    .iter()
                    .filter_map(|entry| {
                        let id = entry.entity?;
                        Some((id, imprint_of(world, world.entity_with_id(id)?)?.root))
                    })
                    .collect();
                reconciliation.register(world);
                report = bringing.write(world, &hold);
                report.entries.extend(said);
                let root_of = |entry: &ReportEntry| {
                    let root = entry.entity.and_then(|id| rooted.get(&id));
                    root.copied().unwrap_or(first)
                };
                about = report.entries.iter().map(root_of).collect();
            }
        }
        let mut followed: Vec<AssetUUID> = self.read.iter().map(|(id, ..)| *id).collect();
        followed.sort();
        revisions.follow(self.read, &self.refused, self.underway.noted);
        FollowOutcome {
            followed,
            refused: sorted(self.refused),
            report,
            about,
        }
    }

    /// Reads all that brings the imprints rooted at `roots`, without writing any of it.
    ///
    /// # Errors
    /// A value of the world cannot be written down or read.
    fn written(
        &self,
        world: &World,
        hold: &ReservationHold,
        roots: &[(EntityId, PersistentId, &Following)],
    ) -> Result<Written, LoadFailure> {
        let apart = roots
            .iter()
            .map(|(entity, root, following)| {
                let naming = Naming::under(&following.slots, following.laid, *root);
                let bringing = following.reconciliation.read(world, hold, &naming)?;
                Ok((*entity, bringing))
            })
            .collect::<Result<Vec<_>, LoadFailure>>()?;
        let bringings: Vec<&Bringing> = apart.iter().map(|(_, bringing)| bringing).collect();
        let first = apart.first().map(|(root, _)| *root);
        let looping = first.filter(|_| are_for_the_whole_scene(world, &bringings));
        let Some(first) = looping else {
            return Ok(Written::Apart(apart));
        };
        let read = self.read.iter();
        let read = read.map(|(id, _, record)| (*id, Arc::clone(record)));
        followed_whole(world, hold, read.collect(), &self.underway.revisions)
            .map(|whole| Written::Whole(first, Box::new(whole)))
    }

    /// Sets every stamp read aside for `failure`, the world left as it is.
    fn refuse_all(self, failure: &LoadFailure) -> FollowOutcome {
        let read = self.read.iter().map(|(id, ..)| *id);
        let mut refused: Vec<_> = read.map(|id| (id, failure.message.clone())).collect();
        refused.extend(self.refused);
        let revisions = &self.underway.revisions;
        revisions.follow(Vec::new(), &refused, self.underway.noted);
        FollowOutcome {
            refused: sorted(refused),
            ..FollowOutcome::default()
        }
    }
}

impl Supersedes for PreparedFollow {}

impl Staged for PreparedFollow {
    /// Leaves the stamps stale, for another follow to be filed.
    fn abandon(self) {}
}

/// What a follow writes, read whole before the first write.
enum Written {
    /// Each imprint by itself, with its root.
    Apart(Vec<(EntityId, Bringing)>),
    /// The scene at once, with the first root, and what the merges of its imprints adapted.
    Whole(EntityId, Box<(Reconciliation, Bringing, Vec<ReportEntry>)>),
}

fn sorted(mut refused: Vec<(AssetUUID, String)>) -> Vec<(AssetUUID, String)> {
    refused.sort();
    refused
}

/// What brings each outermost imprint of one stamp to what was read.
pub(super) struct Following {
    pub(super) reconciliation: Reconciliation,
    pub(super) slots: Slots,
    /// The roots of the imprints nested in it, as laid.
    pub(super) nested: HashSet<PersistentId>,
    /// The root the reconciliation's records are laid under.
    pub(super) laid: PersistentId,
}
