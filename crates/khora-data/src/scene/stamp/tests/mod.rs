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

//! A running world, the stamps its imprints were laid from, and the files they follow.

mod follow;
mod followed_as_loaded;
mod frozen;
mod many_imprints;
mod naming_sleepers;
mod refused_follows;
mod revisions;
mod revisions_told;
mod sleeping_parts;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::sync::LockExt;

use super::{
    collapse, lay_stamp, FollowOutcome, LaidStamps, PreparedFollow, StampRevisions, StampSource,
};
use crate::ecs::{Name, Transform, World};
use crate::scene::sheet::tests::{at, edited, id, level, place};
use crate::scene::{capture_subtree, capture_world, SceneRecord};

/// The stamps' files, as an author edits them while the world runs.
#[derive(Default)]
struct Shelf {
    files: Mutex<HashMap<AssetUUID, SceneRecord>>,
    reads: AtomicUsize,
}

impl Shelf {
    /// Writes `record` over the file of `stamp`.
    fn write(&self, stamp: AssetUUID, record: SceneRecord) {
        self.files.lock_recovered().insert(stamp, record);
    }

    fn remove(&self, stamp: AssetUUID) {
        self.files.lock_recovered().remove(&stamp);
    }

    /// The file of `stamp` as it stands.
    fn file(&self, stamp: AssetUUID) -> SceneRecord {
        self.files.lock_recovered()[&stamp].clone()
    }

    /// How many times a file was read as a stamp.
    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl StampSource for Shelf {
    fn stamp(&self, stamp: AssetUUID) -> Result<SceneRecord, String> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let files = self.files.lock_recovered();
        let file = files.get(&stamp).cloned();
        file.ok_or_else(|| format!("no file for {stamp}"))
    }
}

/// A stamp of two parts: a crate, 1, and its lid, 2.
fn a_crate() -> SceneRecord {
    level(|world| {
        let root = place(world, 1, (Transform::identity(), Name::new("crate")));
        let lid = place(world, 2, (Transform::identity(), Name::new("lid")));
        assert!(world.set_parent(lid, Some(root)));
    })
}

/// `record` with its part `n` renamed.
fn renamed(record: &SceneRecord, n: u64, name: &str) -> SceneRecord {
    edited(record, |world| {
        let part = at(world, n);
        world.get_mut::<Name>(part).expect("named").0 = name.to_owned();
    })
}

/// `record` with a part `n` named `name` hung under its root, 1.
fn with_part(record: &SceneRecord, n: u64, name: &str) -> SceneRecord {
    edited(record, |world| {
        let root = at(world, 1);
        let part = place(world, n, (Transform::identity(), Name::new(name)));
        assert!(world.set_parent(part, Some(root)));
    })
}

/// A world running beside its stamps' files.
struct Running {
    world: World,
    shelf: Arc<Shelf>,
    revisions: Arc<StampRevisions>,
}

impl Running {
    /// An empty world, and no file.
    fn new() -> Self {
        Self {
            world: World::new(),
            shelf: Arc::default(),
            revisions: Arc::default(),
        }
    }

    /// What the world's stamps are read through.
    fn stamps(&self) -> LaidStamps {
        LaidStamps {
            source: self.shelf.clone(),
            revisions: self.revisions.clone(),
        }
    }

    /// A new stamp, its file holding `record`.
    fn stamp(&self, record: SceneRecord) -> AssetUUID {
        let stamp = AssetUUID::new();
        self.shelf.write(stamp, record);
        stamp
    }

    /// The record of a stamp whose root, 1, holds an imprint of `inner` its author
    /// renamed `name`, and the identity of that imprint's root in it.
    fn holding(&self, inner: AssetUUID, name: &str) -> (SceneRecord, PersistentId) {
        let mut world = World::new();
        let root = place(&mut world, 1, (Transform::identity(), Name::new("holder")));
        let nested = lay_stamp(&mut world, inner, &*self.shelf).expect("lays");
        assert!(world.set_parent(nested, Some(root)));
        world.get_mut::<Name>(nested).expect("named").0 = name.to_owned();
        let captured = capture_subtree(&world, root).expect("captures");
        let record = collapse(&captured, &*self.shelf).expect("collapses");
        assert_eq!(record.imprints.len(), 1, "the inner stamp is a link");
        (record, world.persistent_id(nested).expect("an id"))
    }

    fn lay(&mut self, stamp: AssetUUID) -> EntityId {
        let stamps = self.stamps();
        lay_stamp(&mut self.world, stamp, &stamps).expect("the stamp is laid")
    }

    /// Writes `record` over `stamp`'s file, and notes the change.
    fn edit(&self, stamp: AssetUUID, record: SceneRecord) {
        self.shelf.write(stamp, record);
        self.revisions.note_changed([stamp]);
    }

    /// The follow the world asks for, read, if it asks for one.
    fn prepared(&self) -> Option<PreparedFollow> {
        let request = self
            .revisions
            .file_follow(&self.world, self.shelf.clone())?;
        Some(request.prepare())
    }

    /// Asks for no follow: drops what is to be dropped.
    #[track_caller]
    fn asks_for_nothing(&self) {
        let asked = self.revisions.file_follow(&self.world, self.shelf.clone());
        assert!(asked.is_none(), "a follow is asked for: {asked:?}");
    }

    /// Follows the stamps that changed, start to end.
    #[track_caller]
    fn follow(&mut self) -> FollowOutcome {
        let prepared = self.prepared().expect("a follow is asked for");
        prepared.commit(&mut self.world)
    }

    /// The part the stamp calls `n`, in the imprint rooted at `root`.
    #[track_caller]
    fn part(&self, root: EntityId, n: u64) -> EntityId {
        self.nested_part(root, id(n))
    }

    /// The entity known as `inner` in the imprint rooted at `root`.
    #[track_caller]
    fn nested_part(&self, root: EntityId, inner: PersistentId) -> EntityId {
        let root = self.world.persistent_id(root).expect("the root lives");
        self.world
            .entity_with_id(PersistentId::within(root, inner))
            .unwrap_or_else(|| panic!("the imprint has no {inner:?}"))
    }

    /// The name of `entity`.
    #[track_caller]
    fn name(&self, entity: EntityId) -> String {
        let held = self.world.get::<Name>(entity).expect("named");
        held.as_str().to_owned()
    }

    fn rename(&mut self, entity: EntityId, name: &str) {
        self.world.get_mut::<Name>(entity).expect("named").0 = name.to_owned();
    }

    fn captured(&self) -> SceneRecord {
        capture_world(&self.world).expect("the world captures")
    }

    /// The names of the children of `entity`, in order.
    fn children(&self, entity: EntityId) -> Vec<String> {
        let children = self.world.get::<crate::ecs::Children>(entity);
        let children = children.map_or(Vec::new(), |children| children.0.clone());
        children.into_iter().map(|child| self.name(child)).collect()
    }
}
