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

//! Saved games: their file, and a game with zones written and read back.

mod away;
mod damaged;
mod directives;
mod file;
mod hostile;
mod lists;
mod prepared_again;
mod sections;
mod settled;
mod zones;

use std::collections::BTreeMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::math::Vec3;
use khora_core::scene::SceneFile;

use super::{
    capture_save, prepare_save_with, write_save_file, GameToOpen, GameZones, SaveFile,
    SaveOpenError, SavedZone, SheetKey,
};
use crate::ecs::{Name, Transform, World};
use crate::scene::record::ReportEntry;
use crate::scene::sheet::tests::{at, edited, id, level, opened, place};
use crate::scene::{
    write_scene_file, CompactEncoding, Identity, LevelSource, NoStamps, Prepared, SceneRecord,
};
use crate::tests::zone::zone;

/// The level of the game itself.
const HOUSE: &str = "levels/house.kscene";

/// The level of every zone.
const WOOD: &str = "levels/wood.kscene";

/// Returns the id of the level at `path`.
fn asset(path: &str) -> AssetUUID {
    AssetUUID::new_v5(path)
}

/// Returns a place at `x`.
fn placed(x: f32) -> Transform {
    Transform::from_translation(Vec3::new(x, 0.0, 0.0))
}

/// Spawns the entity `n` of a level, called `name`, at `x`.
fn put(world: &mut World, n: u64, name: &str, x: f32) -> EntityId {
    place(world, n, (placed(x), Name::new(name)))
}

/// Returns a level of three trees, 1 to 3.
fn trees() -> SceneRecord {
    level(|world| {
        for n in [1, 2, 3] {
            put(world, n, &format!("Tree {n}"), n as f32);
        }
    })
}

/// Returns the scene file `record` is written to.
fn file(record: &SceneRecord) -> SceneFile {
    write_scene_file(record, &CompactEncoding).expect("the level is written")
}

/// The levels' files.
struct Levels(BTreeMap<AssetUUID, Vec<u8>>);

impl Levels {
    /// Returns the wood's file alone.
    fn new() -> Self {
        let wood = file(&trees()).to_bytes();
        Self(BTreeMap::from([(asset(WOOD), wood)]))
    }
}

impl LevelSource for Levels {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        let file = self.0.get(&id).cloned();
        file.ok_or_else(|| format!("no level {id}"))
    }
}

/// Returns what was done in the trees of zone `n`, of the game's own house for `None`: the first
/// is moved to `x`, and one called "Made" is made as the entity `made`.
fn sheet(n: Option<u64>, x: f32, made: u64) -> SceneFile {
    // A zone's entities are known within it.
    let below = level(|world| {
        for one in [1, 2, 3] {
            let tree = put(world, one, &format!("Tree {one}"), one as f32);
            if let Some(n) = n {
                let known = PersistentId::within(zone(n).as_id(), id(one));
                world.set_persistent_id(tree, known);
            }
        }
    });
    let mut world = opened(&below);
    let named = |one: &EntityId| {
        let name = world.get::<Name>(*one);
        name.is_some_and(|name| name.as_str() == "Tree 1")
    };
    let tree = world.iter_entities().find(named).expect("a tree");
    assert!(world.set_component(tree, placed(x)));
    put(&mut world, made, "Made", x);
    let path = if n.is_some() { WOOD } else { HOUSE };
    let save = capture_save(&world, asset(path), &below, &NoStamps).expect("it is captured");
    write_save_file(&save, &CompactEncoding).expect("the sheet is written")
}

/// Returns the zone of number `n`, of the wood.
fn saved_zone(n: u64, is_open: bool) -> SavedZone {
    SavedZone {
        zone: zone(n),
        level: asset(WOOD),
        is_open,
        names: Vec::new(),
        asleep: Vec::new(),
        guests: Vec::new(),
    }
}

/// Returns a saved game over a house, zone 2 open then zone 1, zone 3 left.
fn a_save() -> SaveFile {
    let mut save = SaveFile::default();
    save.level = Some(asset(HOUSE));
    save.zones = [(2, true), (1, true), (3, false)]
        .map(|(n, is_open)| saved_zone(n, is_open))
        .into();
    save.active = Some(zone(1));
    save.set_sheet(SheetKey::Game, sheet(None, 10.0, 100));
    for n in [1, 2, 3] {
        let key = SheetKey::Zone(zone(n));
        save.set_sheet(key, sheet(Some(n), 10.0 + n as f32, 100 + n));
    }
    save
}

/// What a game read back holds, to land.
type Read = Result<(Prepared, Vec<ReportEntry>, GameZones), SaveOpenError>;

/// Prepares the load of `save` in `world`, over the house and the wood of [`trees`].
fn prepare(world: &mut World, save: &SceneFile) -> Read {
    let house = file(&trees());
    prepare_over(world, save, Some((asset(HOUSE), &house)), &Levels::new())
}

/// Prepares the load of `save` in `world`, over `level` and the zones' levels in `levels`.
fn prepare_over(
    world: &mut World,
    save: &SceneFile,
    level: Option<(AssetUUID, &SceneFile)>,
    levels: &Levels,
) -> Read {
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    let game = GameToOpen {
        save,
        level,
        levels,
        without: &[],
    };
    prepare_save_with(&catalog, hold, game, &NoStamps)
}

/// Lands `prepared` in `world`, which nothing refuses.
#[track_caller]
fn land(prepared: Prepared, world: &mut World) {
    let applied = prepared.commit(world, Identity::Keep);
    assert_eq!(applied.report.entries, []);
}

/// Returns where the entity called `name` of `zone` stands.
#[track_caller]
fn x_of(world: &World, zone: Option<ZoneId>, name: &str) -> f32 {
    let is_it = |one: &EntityId| {
        let called = world.get::<Name>(*one);
        called.is_some_and(|called| called.as_str() == name) && world.zone_of(*one) == zone
    };
    let found: Vec<EntityId> = world.iter_entities().filter(is_it).collect();
    let [one] = found.as_slice() else {
        panic!("{} `{name}` in {zone:?}, not one", found.len());
    };
    world.get::<Transform>(*one).expect("placed").translation.x
}
