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

//! The follows of the live imprints: a request filed at a boundary is prepared
//! by the `loading` family off the frame, and staged under its lease.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetUUID, IndexTicket};
use khora_core::ecs::entity::EntityId;
use khora_core::lane::Reserve;
use khora_core::sync::LockExt;
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::{
    capture_subtree, lay_stamp, FollowRequest, LaidStamps, PreparedFollow, SceneRecord,
    StampRevisions, StampSource,
};

use super::{index, indexed_tickets, landed, paced, run, rush, Filed, INDEX};

/// Stamps held in memory, which a test edits as their files would be.
#[derive(Default)]
struct Library(Mutex<HashMap<AssetUUID, SceneRecord>>);

impl StampSource for Library {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        (self.0.lock_recovered().get(&id).cloned()).ok_or_else(|| format!("no stamp {id}"))
    }
}

/// Returns a stamp of one entity called `name`.
fn stamp(name: &str) -> SceneRecord {
    let mut world = World::new();
    let root = world.spawn((Transform::identity(), Name::new(name)));
    world.mark_authored(root).expect("authored");
    capture_subtree(&world, root).expect("the stamp captures")
}

/// A world holding one imprint, whose stamp's file changed since it was laid.
struct Edited {
    world: World,
    imprint: EntityId,
    crate_stamp: AssetUUID,
    laid: LaidStamps,
}

impl Edited {
    fn new() -> Self {
        let (library, crate_stamp) = (Arc::new(Library::default()), AssetUUID::new());
        let revisions = Arc::new(StampRevisions::new());
        library
            .0
            .lock_recovered()
            .insert(crate_stamp, stamp("Crate"));
        let laid = LaidStamps {
            source: Arc::clone(&library) as _,
            revisions: Arc::clone(&revisions),
        };
        let mut world = World::new();
        let imprint = lay_stamp(&mut world, crate_stamp, &laid).expect("the crate is laid");
        library
            .0
            .lock_recovered()
            .insert(crate_stamp, stamp("Crate Mk2"));
        revisions.note_changed([crate_stamp]);
        Self {
            world,
            imprint,
            crate_stamp,
            laid,
        }
    }

    /// The follow its imprint asks for.
    fn request(&self) -> FollowRequest {
        self.laid
            .revisions
            .file_follow(&self.world, Arc::clone(&self.laid.source))
            .expect("a stale stamp asks for a follow")
    }

    /// Commits the one follow `reserve` holds, and returns the imprint's name then.
    fn name_once_committed(&mut self, reserve: &Reserve) -> String {
        let [follow] = <[PreparedFollow; 1]>::try_from(reserve.take::<PreparedFollow>())
            .unwrap_or_else(|other| panic!("one follow is staged, not {}", other.len()));
        let outcome = follow.commit(&mut self.world);
        assert_eq!(outcome.followed, [self.crate_stamp]);
        let name = self.world.get::<Name>(self.imprint).expect("named");
        name.as_str().to_owned()
    }
}

/// **A follow filed is prepared by either lane**, and what it stages brings the
/// imprints to the stamp's file.
#[test]
fn either_lane_prepares_the_follow_filed() {
    for (lane, mut runs) in [
        ("rush", Box::new(rush()) as Box<dyn super::AnyLane>),
        ("paced", Box::new(paced())),
    ] {
        let mut edited = Edited::new();
        let filed = Filed::knowing(&[]);
        filed.follows.send(edited.request());

        let reserve = landed([run(&mut *runs, &filed, None)]);

        assert!(filed.follows.is_empty(), "{lane}: the request is taken");
        assert_eq!(edited.name_once_committed(&reserve), "Crate Mk2", "{lane}");
    }
}

/// **A follow is staged under its lease**: when the revisions held moved before
/// a frame start received it, it is dropped, the stamp still to be followed.
#[test]
fn a_follow_whose_revisions_moved_while_it_waited_is_dropped() {
    let edited = Edited::new();
    let filed = Filed::knowing(&[]);
    filed.follows.send(edited.request());

    let staging = run(&mut rush(), &filed, None);
    let revisions = &edited.laid.revisions;
    let then = StampRevisions::new();
    then.as_laid(edited.crate_stamp, || Ok(stamp("Crate Mk0")))
        .expect("read");
    revisions.put_back(&then.held_now());
    let reserve = landed([staging]);

    assert!(reserve.take::<PreparedFollow>().is_empty());
    assert!(revisions.is_stale(edited.crate_stamp));
}

/// **The paced lane leaves a follow past its budget in its channel**, behind the
/// index the stamps are read through, and takes it at its next run.
#[test]
fn a_follow_past_the_budget_waits_behind_the_index() {
    let mut edited = Edited::new();
    let filed = Filed::knowing(&[]);
    filed.follows.send(edited.request());
    filed.file_indexes(&[index(1, "game")]);

    let first = landed([run(&mut paced(), &filed, Some(INDEX))]);
    assert_eq!(indexed_tickets(&first), [IndexTicket(1)]);
    assert!(first.take::<PreparedFollow>().is_empty());
    assert_eq!(filed.follows.len(), 1, "the follow waits");

    let second = landed([run(&mut paced(), &filed, Some(INDEX))]);
    assert_eq!(edited.name_once_committed(&second), "Crate Mk2");
}

/// A library whose every read panics, as a decoder's bug does.
struct Panicking;

impl StampSource for Panicking {
    fn stamp(&self, _id: AssetUUID) -> Result<SceneRecord, String> {
        panic!("the stamp's decoder has a bug")
    }
}

/// **A stamp whose reading panics is refused, as one that does not read**: its reason
/// is told, and it is not read again at every frame until something changes.
#[test]
fn a_stamp_whose_reading_panics_is_refused_until_something_changes() {
    let edited = Edited::new();
    let revisions = &edited.laid.revisions;
    let filed = Filed::knowing(&[]);
    let request = revisions.file_follow(&edited.world, Arc::new(Panicking));
    filed
        .follows
        .send(request.expect("a stale stamp asks for a follow"));

    let mut world = edited.world;
    let reserve = landed([run(&mut rush(), &filed, None)]);
    for follow in reserve.take::<PreparedFollow>() {
        follow.commit(&mut world);
    }

    assert_eq!(revisions.refusals().len(), 1, "nothing says why it stays");
    assert!(
        revisions.file_follow(&world, Arc::new(Panicking)).is_none(),
        "it is read again at once, to panic again"
    );
}
