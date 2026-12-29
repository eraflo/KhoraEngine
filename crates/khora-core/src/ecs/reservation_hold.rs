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

//! Entity ids held for a load prepared off the frame.
//!
//! A reservation made through the [`EntityReserver`] lasts one frame: the
//! world takes back, at the frame's end, every id handed out and not
//! committed. A load prepared off the frame takes longer than that, so it
//! reserves under a [`ReservationHold`]: ids held this way are not taken back
//! at the frame's end. They stay held until the load commits them, or until
//! the load is abandoned or the hold dropped, which hands them out again.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::ecs::entity::EntityId;
use crate::ecs::EntityReserver;
use crate::sync::LockExt;

/// Ids one load reserves, held across frames until it commits them or gives
/// them back. Dropping the hold gives back every id it still holds.
#[derive(Debug)]
pub struct ReservationHold {
    reserver: Arc<EntityReserver>,
    /// The ids reserved through this hold and still held by it.
    // A panic while held leaves a list of ids: still distinct.
    ids: Mutex<HashSet<EntityId>>,
    /// Ids held for this hold before it reserves anything — slots the world
    /// freed — handed out by [`reserve`](Self::reserve) first.
    spare: Mutex<Vec<EntityId>>,
}

impl ReservationHold {
    /// Returns an id no other reservation and no live entity holds, held until the
    /// load commits it or the hold gives it back. Never fails.
    pub fn reserve(&self) -> EntityId {
        let spare = self.spare.lock_recovered().pop();
        let id = spare.unwrap_or_else(|| self.reserver.reserve_held());
        self.ids.lock_recovered().insert(id);
        id
    }

    /// Commits `ids`, each one this hold reserved: the hold gives them back no more,
    /// and the world brings them to life. `false`, committing none, if it does not hold one.
    pub fn commit(&self, ids: &[EntityId]) -> bool {
        let mut held = self.ids.lock_recovered();
        if !ids.iter().all(|id| held.contains(id)) {
            return false;
        }
        for id in ids {
            held.remove(id);
        }
        self.reserver.commit_held(ids)
    }

    /// Makes the ids this hold reserved and did not commit ready to reserve
    /// again, before any other: a load prepared again reuses them.
    pub fn recycle(&self) {
        let ids = self.take_ids();
        self.spare.lock_recovered().extend(ids);
    }

    /// Returns whether this hold reserves through `reserver`.
    pub fn is_over(&self, reserver: &Arc<EntityReserver>) -> bool {
        Arc::ptr_eq(&self.reserver, reserver)
    }

    /// Takes every id reserved and not committed, the highest index first.
    ///
    /// What takes them back hands the last out first: the lowest index comes
    /// back first, whatever order the set holds them in.
    fn take_ids(&self) -> Vec<EntityId> {
        let mut ids: Vec<EntityId> = std::mem::take(&mut *self.ids.lock_recovered())
            .into_iter()
            .collect();
        ids.sort_unstable_by_key(|id| std::cmp::Reverse((id.index, id.generation)));
        ids
    }
}

impl Drop for ReservationHold {
    /// Gives back every id the hold still holds: the next reservations hand
    /// them out again.
    fn drop(&mut self) {
        let ids = self.take_ids();
        let spare = std::mem::take(&mut *self.spare.lock_recovered());
        self.reserver.give_back_held(ids.into_iter().chain(spare));
    }
}

impl EntityReserver {
    /// Returns a hold over this reserver: ids reserved through it survive the frame's
    /// end until committed, abandoned or dropped.
    pub fn hold(self: &Arc<Self>) -> ReservationHold {
        self.hold_these(Vec::new())
    }

    /// Returns a hold over this reserver that holds `ids` and hands them out first.
    ///
    /// `ids` are slots the owning world took out of its free list; no frame's
    /// end takes them back until they are committed or given back.
    pub fn hold_these(self: &Arc<Self>, ids: Vec<EntityId>) -> ReservationHold {
        self.hold_ids(&ids);
        ReservationHold {
            reserver: Arc::clone(self),
            ids: Mutex::new(HashSet::new()),
            spare: Mutex::new(ids),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// **A held id is not the frame's to take back.**
    ///
    /// What the world releases at a frame's end is what the reserver calls unspent: a
    /// hold's ids are never among them, an ordinary reservation's are.
    #[test]
    fn ids_reserved_under_a_hold_are_not_taken_back_as_unspent() {
        let reserver = Arc::new(EntityReserver::new());
        let hold = reserver.hold();

        let held: Vec<EntityId> = (0..4).map(|_| hold.reserve()).collect();
        let ordinary = reserver.reserve();

        let unspent = reserver.take_unspent();
        assert_eq!(unspent, vec![ordinary], "only the ordinary id is unspent");
        for id in &held {
            assert!(!unspent.contains(id), "{id:?} is held, not unspent");
        }
    }

    /// **A dropped hold gives its ids back**: the next reservations hand them
    /// out again, rather than indices past them.
    #[test]
    fn a_dropped_hold_hands_its_ids_out_again() {
        let reserver = Arc::new(EntityReserver::new());
        let hold = reserver.hold();
        let held: HashSet<EntityId> = (0..3).map(|_| hold.reserve()).collect();

        drop(hold);

        let next: HashSet<EntityId> = (0..3).map(|_| reserver.reserve()).collect();
        assert_eq!(
            next, held,
            "the dropped hold's ids were not handed out again"
        );
    }

    /// **A recycled hold hands its uncommitted ids out again, first**: a load
    /// prepared again reuses them.
    #[test]
    fn a_recycled_hold_hands_its_uncommitted_ids_out_again_first() {
        let reserver = Arc::new(EntityReserver::new());
        let hold = reserver.hold();
        let committed = hold.reserve();
        let kept = hold.reserve();
        assert!(hold.commit(&[committed]));

        hold.recycle();

        assert_eq!(hold.reserve(), kept);
        assert_ne!(hold.reserve(), committed, "a committed id is never reused");
    }

    /// **A batch commits whole or not at all**: with an id of another hold in it, the hold keeps
    /// its own and gives them back.
    #[test]
    fn a_batch_with_an_id_the_hold_does_not_hold_commits_none() {
        let reserver = Arc::new(EntityReserver::new());
        let (hold, other) = (reserver.hold(), reserver.hold());
        let own = [hold.reserve(), hold.reserve()];
        let foreign = other.reserve();

        assert!(!hold.commit(&[own[0], foreign, own[1]]));

        hold.recycle();
        assert_eq!([hold.reserve(), hold.reserve()], own, "still its own");
        assert!(hold.commit(&own));
        assert!(!hold.commit(&own), "committed already");
        assert!(other.commit(&[foreign]), "the other's is untouched");
    }

    /// **Ids come back in one order**, lowest first, whether the hold recycles them or is dropped.
    #[test]
    fn ids_given_back_are_handed_out_again_in_index_order() {
        let reserver = Arc::new(EntityReserver::new());
        let hold = reserver.hold();
        let first: Vec<EntityId> = (0..32).map(|_| hold.reserve()).collect();

        hold.recycle();
        let recycled: Vec<EntityId> = (0..32).map(|_| hold.reserve()).collect();
        assert_eq!(recycled, first, "recycled");

        drop(hold);
        let given_back: Vec<EntityId> = (0..32).map(|_| reserver.reserve()).collect();
        assert_eq!(given_back, first, "given back");
    }

    /// **A hold is over the reserver it was made from**, and no other.
    #[test]
    fn a_hold_is_over_the_reserver_it_was_made_from() {
        let reserver = Arc::new(EntityReserver::new());
        let other = Arc::new(EntityReserver::new());
        let hold = reserver.hold();

        assert!(hold.is_over(&reserver));
        assert!(!hold.is_over(&other));
    }

    /// **A hold over given ids hands them out first, and the frame's end does
    /// not take them back.**
    #[test]
    fn a_hold_over_given_ids_hands_them_out_first() {
        let reserver = Arc::new(EntityReserver::new());
        let given = EntityId {
            index: 7,
            generation: 1,
        };
        let hold = reserver.hold_these(vec![given]);

        assert_eq!(hold.reserve(), given);
        assert!(reserver.take_unspent().is_empty(), "held, not unspent");
        assert!(hold.commit(&[given]));
    }

    /// **A hold's ids are its own.** Holds, and ordinary reservations, taken
    /// from several threads at once never hand out the same id twice.
    #[test]
    fn held_and_ordinary_reservations_never_share_an_id() {
        const THREADS: usize = 4;
        const EACH: usize = 500;
        let reserver = Arc::new(EntityReserver::new());

        let taken: Vec<Vec<EntityId>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..THREADS)
                .map(|thread| {
                    let reserver = Arc::clone(&reserver);
                    scope.spawn(move || {
                        let hold = reserver.hold();
                        let ids: Vec<EntityId> = (0..EACH)
                            .map(|i| {
                                if (thread + i) % 2 == 0 {
                                    hold.reserve()
                                } else {
                                    reserver.reserve()
                                }
                            })
                            .collect();
                        // Kept alive until every id is counted.
                        std::mem::forget(hold);
                        ids
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("a reserving thread panicked"))
                .collect()
        });

        let all: Vec<EntityId> = taken.into_iter().flatten().collect();
        let distinct: HashSet<EntityId> = all.iter().copied().collect();
        assert_eq!(distinct.len(), THREADS * EACH, "an id was handed out twice");
    }

    /// A hold travels with the load it reserves for: prepared on a worker,
    /// committed on the frame's thread.
    #[test]
    fn a_hold_can_be_sent_to_another_thread() {
        fn sendable<T: Send + 'static>() {}
        sendable::<ReservationHold>();

        let reserver = Arc::new(EntityReserver::new());
        let hold = reserver.hold();
        let (hold, id) = std::thread::scope(|scope| {
            scope
                .spawn(move || {
                    let id = hold.reserve();
                    (hold, id)
                })
                .join()
                .expect("the worker panicked")
        });
        assert!(
            !reserver.take_unspent().contains(&id),
            "an id held on a worker is still held"
        );
        drop(hold);
    }
}
