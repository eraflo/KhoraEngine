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

//! A snapshot carries the stamps its imprints were laid from, not the files as they stand.

use khora_core::asset::AssetUUID;
use khora_core::scene::SceneFile;
use khora_data::ecs::Name;
use khora_data::scene::snapshot::{prepare_snapshot, prepare_snapshot_with, write_snapshot};
use khora_data::scene::{prepare, NoStamps, StampSource};

use super::running_stamps::Project;
use super::stamp_sample::*;
use super::*;

/// A project whose world holds a tower, itself holding a turret, and a third
/// stamp read by nobody's imprint.
struct Towered {
    project: Project,
    turret: Turret,
    turret_stamp: AssetUUID,
    tower_stamp: AssetUUID,
    tower: Tower,
    /// The identity of the turret's root in the world.
    nested: PersistentId,
}

fn towered() -> Towered {
    let turret = turret();
    let [turret_stamp, tower_stamp, unused] = std::array::from_fn(|_| AssetUUID::new());
    let mut project = Project::default();
    project.write(turret_stamp, turret.record.clone());
    let tower = tower(turret_stamp, &project.files.now());
    project.write(tower_stamp, tower.record.clone());
    project.write(unused, turret.record.clone());
    let imprint = project.lay(tower_stamp);
    project.stamps().stamp(unused).expect("read");
    Towered {
        nested: PersistentId::within(imprint, tower.turret_root),
        project,
        turret,
        turret_stamp,
        tower_stamp,
        tower,
    }
}

impl Towered {
    /// Renames the sight in the turret's file.
    fn edit_the_turret(&self) {
        let (newer, ()) = edited(&self.turret.record, |stamp| {
            let sight = entity(stamp, self.turret.sight);
            stamp.get_mut::<Name>(sight).expect("named").0 = "Sight Mk2".to_owned();
        });
        self.project.write(self.turret_stamp, newer);
    }

    fn snapshot(&self) -> SceneFile {
        let file = write_snapshot(&self.project.world, &self.project.stamps())
            .unwrap_or_else(|e| panic!("the snapshot failed: {e}"));
        SceneFile::from_bytes(&file.to_bytes()).expect("a snapshot file parses")
    }

    /// The stamps the world was laid from, by id.
    fn laid_from(&self) -> BTreeMap<AssetUUID, SceneRecord> {
        BTreeMap::from([
            (self.turret_stamp, self.turret.record.clone()),
            (self.tower_stamp, self.tower.record.clone()),
        ])
    }

    /// The name of the sight of the turret, in `world`.
    fn sight(&self, world: &World) -> String {
        let sight = PersistentId::within(self.nested, self.turret.sight);
        name(world, entity(world, sight))
    }
}

/// The nested one with the outer one, and none no imprint uses; whichever way it is prepared.
#[test]
fn a_snapshot_brings_back_the_stamps_it_was_taken_with() {
    let towered = towered();
    towered.edit_the_turret();

    let file = towered.snapshot();

    let mut world = World::new();
    let prepared = prepare_snapshot(&mut world, file.clone()).expect("prepares");
    let given: BTreeMap<_, _> = prepared.stamps().iter().cloned().collect();
    assert_eq!(given, towered.laid_from());
    assert_eq!(prepared.stamps().len(), 2, "each once");
    let applied = prepared.commit(&mut world, Identity::Keep);
    assert!(applied.report.is_clean(), "{:?}", applied.report);
    assert_same_world(&towered.project.world, &world, "the snapshot");

    let other = World::new();
    let prepared = prepare_snapshot_with(&other.load_catalog(), other.hold_reservations(), file)
        .expect("prepares off the frame");
    let given: BTreeMap<_, _> = prepared.stamps().iter().cloned().collect();
    assert_eq!(given, towered.laid_from());
}

/// Taken, then the turret's file edited and followed, then restored: the imprints
/// stand as they were, and follow the edit again.
#[test]
fn a_restored_snapshot_follows_the_files_edited_since() {
    let mut towered = towered();
    let file = towered.snapshot();
    towered.edit_the_turret();
    towered.project.follow();
    assert_eq!(towered.sight(&towered.project.world), "Sight Mk2");

    let mut world = World::new();
    let prepared = prepare_snapshot(&mut world, file).expect("prepares");
    let stamps = prepared.stamps().to_vec();
    prepared.commit(&mut world, Identity::Keep);
    towered.project.world = world;
    towered.project.stamps().restore(stamps);

    assert_eq!(towered.sight(&towered.project.world), "Sight");
    let held = towered.project.stamps().stamp(towered.turret_stamp);
    assert_eq!(held, Ok(towered.turret.record.clone()));
    towered.project.follow();
    assert_eq!(towered.sight(&towered.project.world), "Sight Mk2");
}

/// A snapshot keeps every value of the world: a stamp nobody can read costs it nothing.
#[test]
fn a_snapshot_is_written_without_a_stamp_that_does_not_read() {
    let towered = towered();
    let file = write_snapshot(&towered.project.world, &NoStamps).expect("written");

    let mut world = World::new();
    let prepared = prepare_snapshot(&mut world, file).expect("prepares");

    assert_eq!(prepared.stamps(), []);
    prepared.commit(&mut world, Identity::Keep);
    assert_same_world(&towered.project.world, &world, "the snapshot");
}

#[test]
fn a_load_from_a_record_brings_no_stamp() {
    let mut world = World::new();
    let record = capture_world(&towered().project.world).expect("captures");
    let prepared = prepare(&mut world, record).expect("prepares");
    assert_eq!(prepared.stamps(), []);
    prepared.abandon(&mut world);
}

/// Cut short or altered anywhere, its stamps included, it is an error, never a panic.
#[test]
fn a_damaged_snapshot_with_stamps_is_an_error_not_a_panic() {
    let file = towered().snapshot();
    let mut world = World::new();
    let altered = |payload: Vec<u8>| {
        let mut header = file.header.clone();
        header.payload_length = payload.len() as u64;
        SceneFile { header, payload }
    };
    for end in 0..file.payload.len() {
        let cut = altered(file.payload[..end].to_vec());
        assert!(
            prepare_snapshot(&mut world, cut).is_err(),
            "a prefix of {end} bytes was accepted"
        );
    }
    for at in 0..file.payload.len() {
        let mut payload = file.payload.clone();
        payload[at] ^= 0xFF;
        if let Ok(prepared) = prepare_snapshot(&mut world, altered(payload)) {
            prepared.abandon(&mut world);
        }
    }
    assert_eq!(world.entity_count(), 0);
}

/// Taken out, the stamps leave the load as it was: it commits the same world.
#[test]
fn a_load_commits_without_the_stamps_taken_out_of_it() {
    let towered = towered();
    let mut world = World::new();
    let mut prepared = prepare_snapshot(&mut world, towered.snapshot()).expect("prepares");

    let taken: BTreeMap<_, _> = prepared.take_stamps().into_iter().collect();

    assert_eq!(taken, towered.laid_from());
    assert!(prepared.stamps().is_empty());
    prepared.commit(&mut world, Identity::Keep);
    assert_same_world(&towered.project.world, &world, "the snapshot");
}
