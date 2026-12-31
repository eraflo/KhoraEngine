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

//! Scenes whose stamps cannot be read: the failure names them, and a source may say which to go
//! without.

use std::collections::BTreeSet;

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;
use khora_data::ecs::{Imprint, Name, Transform, World};
use khora_data::scene::{
    apply, capture_subtree, capture_world, collapse, expand, lay_stamp, Identity, LoadFailure,
    NoStamps, SceneRecord, StampSource,
};

/// Stamps read from memory, and those the game goes without.
#[derive(Default)]
struct Shelf {
    stamps: Vec<(AssetUUID, SceneRecord)>,
    left_out: BTreeSet<AssetUUID>,
}

impl Shelf {
    /// Returns the shelf with a stamp of one entity called `name` more, and its id.
    fn with(mut self, name: &str) -> (Self, AssetUUID) {
        let mut world = World::new();
        let root = world.spawn((Transform::identity(), Name::new(name)));
        world.set_persistent_id(root, PersistentId::authored(1));
        let record = capture_subtree(&world, root).expect("the stamp captures");
        let id = AssetUUID::new_v5(name);
        self.stamps.push((id, record));
        (self, id)
    }
}

impl StampSource for Shelf {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let mut stamps = self.stamps.iter();
        let found = stamps.find(|(known, _)| *known == id);
        let (_, record) = found.ok_or_else(|| format!("no stamp {id}"))?;
        Ok(record.clone())
    }

    fn is_left_out(&self, id: AssetUUID) -> bool {
        self.left_out.contains(&id)
    }
}

/// Returns a scene of one tree and two imprints of each of `laid`.
fn scene(shelf: &Shelf, laid: &[AssetUUID]) -> SceneRecord {
    let mut world = World::new();
    let tree = world.spawn((Transform::identity(), Name::new("Tree")));
    world.set_persistent_id(tree, PersistentId::authored(1));
    for stamp in laid.iter().chain(laid) {
        lay_stamp(&mut world, *stamp, shelf).expect("the stamp is laid");
    }
    let record = capture_world(&world).expect("the scene captures");
    collapse(&record, shelf).expect("the scene links to its stamps")
}

/// **A failure names what it lacks**, or nothing, beside what it says.
#[test]
fn a_failure_names_what_it_lacks() {
    let lamp = AssetUUID::new_v5("lamp");

    let [plain, of_a_lamp] = [
        LoadFailure::new("it does not read"),
        LoadFailure::of_missing(lamp, "no lamp"),
    ];

    assert_eq!(
        (plain.message.as_str(), plain.missing),
        ("it does not read", vec![])
    );
    assert!(plain.report.is_clean() && of_a_lamp.report.is_clean());
    assert_eq!(
        (of_a_lamp.message.as_str(), of_a_lamp.missing),
        ("no lamp", vec![lamp])
    );
}

/// **A scene that lacks a stamp names it**, once though it holds two imprints of it, and not one
/// that is there.
#[test]
fn a_scene_names_the_stamp_it_lacks() {
    let (shelf, lamp) = Shelf::default().with("Lamp");
    let (mut shelf, chair) = shelf.with("Chair");
    let scene = scene(&shelf, &[chair, lamp]);
    shelf.stamps.retain(|(id, _)| *id == chair);

    let refused = expand(&scene, &shelf).expect_err("the lamp is missing");

    assert_eq!(refused.missing, [lamp], "{refused}");
}

/// **An imprint of a stamp its source leaves out is left out of what is read**, and is no reason
/// to refuse; no source leaves one out unless it says so.
#[test]
fn an_imprint_of_a_stamp_left_out_is_not_read() {
    let (shelf, lamp) = Shelf::default().with("Lamp");
    let (mut shelf, chair) = shelf.with("Chair");
    let scene = scene(&shelf, &[lamp, chair]);
    shelf.stamps.retain(|(id, _)| *id == chair);
    shelf.left_out.insert(lamp);

    let read = expand(&scene, &shelf);

    let read = read.unwrap_or_else(|error| panic!("the lamp is left out: {error}"));
    let mut world = World::new();
    apply(&mut world, &read, Identity::Keep).expect("it opens");
    let named = |name: &str| {
        let is_it = |one| world.get::<Name>(one).is_some_and(|n| n.as_str() == name);
        world.iter_entities().filter(|one| is_it(*one)).count()
    };
    assert_eq!(["Tree", "Chair", "Lamp"].map(named), [1, 2, 0]);
    let imprints = world.iter_entities();
    let stamps = imprints.filter_map(|one| world.get::<Imprint>(one));
    assert!(stamps
        .map(|imprint| imprint.stamp)
        .all(|stamp| stamp == chair));
    assert!(!NoStamps.is_left_out(lamp));
}
