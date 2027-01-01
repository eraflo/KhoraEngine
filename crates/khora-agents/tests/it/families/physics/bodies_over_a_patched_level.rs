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

//! A pile saved at rest, loaded over its level as it stands today: it does not settle again over
//! the same one, and falls once a patch took its floor away.

use std::collections::BTreeSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::math::Vec3;
use khora_core::scene::SceneFile;
use khora_data::ecs::{BodyMotion, Name, RigidBody, World};
use khora_data::scene::{
    apply, capture_world, prepare_save_with, prepare_zone_with, read_scene_file, write_game,
    write_scene_file, CompactEncoding, GameToOpen, GameToSave, GameZones, Identity, NoLevels,
    NoStamps, ZoneOpening, ZoneSheet,
};

use super::rig::{Rig, HALF, SIZE};

/// The level of these tests.
const YARD: &str = "levels/yard.kscene";

/// How many crates the pile has.
const CRATES: usize = 3;

/// How far a body asleep may stray, in metres.
const STILL: f32 = 1e-3;

/// Returns the entities of `world` called `name`.
fn named(world: &World, name: &str) -> Vec<EntityId> {
    let is_called = |one: &EntityId| {
        let called = world.get::<Name>(*one);
        called.is_some_and(|called| called.as_str() == name)
    };
    world.iter_entities().filter(is_called).collect()
}

/// Returns the file `world` is written to, as a level.
fn written(world: &World) -> SceneFile {
    let record = capture_world(world).expect("the level is captured");
    write_scene_file(&record, &CompactEncoding).expect("the level is written")
}

/// Returns a level of a floor and of crates above one another, each a little above what it
/// will rest on.
fn yard() -> SceneFile {
    let mut rig = Rig::new();
    let floor = rig.spawn_ground();
    rig.world
        .add_component(floor, Name::new("Floor"))
        .expect("it had no name");
    for n in 0..CRATES {
        let below = n as f32;
        let height = HALF + below * SIZE + 0.05 * (below + 1.0);
        let one = rig.spawn_crate(Vec3::new(0.0, height, 0.0));
        rig.world
            .add_component(one, Name::new("Crate"))
            .expect("it had no name");
    }
    let entities: Vec<EntityId> = rig.world.iter_entities().collect();
    for entity in entities {
        rig.world.mark_authored(entity).expect("a live entity");
    }
    written(&rig.world)
}

/// Returns `level`, its floor taken out by a patch.
fn without_floor(level: &SceneFile) -> SceneFile {
    let record = read_scene_file(level).expect("the level reads");
    let mut world = World::new();
    apply(&mut world, &record, Identity::Keep).expect("the level loads");
    let [floor] = named(&world, "Floor")[..] else {
        panic!("the level has one floor");
    };
    assert!(world.despawn(floor));
    written(&world)
}

/// Returns the crates of `rig`, the lowest first.
#[track_caller]
fn crates(rig: &Rig) -> Vec<EntityId> {
    let mut crates = named(&rig.world, "Crate");
    crates.sort_by(|a, b| rig.pose(*a).0.y.total_cmp(&rig.pose(*b).0.y));
    assert_eq!(crates.len(), CRATES);
    crates
}

/// Whether the provider holds `entity`'s body at rest.
fn is_asleep(rig: &Rig, entity: EntityId) -> bool {
    let body = rig.world.get::<RigidBody>(entity);
    let handle = body.and_then(|body| body.handle).expect("it is simulated");
    let provider = rig.provider.lock().expect("provider mutex");
    provider.is_body_asleep(handle)
}

/// Runs `rig` until its pile sleeps, and returns where each crate lies, the lowest first.
#[track_caller]
fn settled(rig: &mut Rig) -> Vec<Vec3> {
    rig.frames(600);
    let crates = crates(rig);
    for one in &crates {
        let motion = rig.world.get::<BodyMotion>(*one).expect("it is simulated");
        assert!(motion.asleep, "premise: the pile sleeps, {motion:?}");
    }
    crates.iter().map(|one| rig.pose(*one).0).collect()
}

/// Asserts the pile of `rig` lies where `lay` says for 200 frames, asleep from the first.
#[track_caller]
fn assert_sleeps_on(rig: &mut Rig, lay: &[Vec3]) {
    for frame in 1..=200 {
        rig.frame();
        for (one, lay) in crates(rig).into_iter().zip(lay) {
            assert!(is_asleep(rig, one), "awake at frame {frame}");
            let strayed = (rig.pose(one).0 - *lay).length();
            assert!(strayed < STILL, "{strayed} m away at frame {frame}");
        }
    }
}

/// Asserts every crate of `rig` fell well below where `lay` says within two seconds.
#[track_caller]
fn assert_falls(rig: &mut Rig, lay: &[Vec3]) {
    rig.frames(120);
    for (one, lay) in crates(rig).into_iter().zip(lay) {
        let fell = lay.y - rig.pose(one).0.y;
        assert!(
            fell > 1.0,
            "a crate whose floor is gone fell by {fell} m, asleep: {}",
            is_asleep(rig, one)
        );
    }
}

/// Plays the game of the level [`YARD`] until its pile sleeps, saves it, and loads it over what
/// `patch` makes of that level; returns it, and where the pile lay.
fn saved_and_loaded(patch: fn(&SceneFile) -> SceneFile) -> (Rig, Vec<Vec3>) {
    let (id, level) = (AssetUUID::new_v5(YARD), yard());
    let mut world = World::new();
    let record = read_scene_file(&level).expect("the level reads");
    apply(&mut world, &record, Identity::Keep).expect("the level loads");
    let mut playing = Rig::of(world);
    let lay = settled(&mut playing);
    let game = GameToSave {
        world: &playing.world.photo(),
        level: Some((id, &level)),
        zones: &GameZones::default(),
        levels: &NoLevels,
    };
    let (save, _) = write_game(game, &CompactEncoding, &NoStamps).expect("the game is written");

    let today = patch(&level);
    let mut world = World::new();
    let game = GameToOpen {
        save: &save,
        level: Some((id, &today)),
        levels: &NoLevels,
        without: &[],
    };
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    let read = prepare_save_with(&catalog, hold, game, &NoStamps);
    let (prepared, _, _) = read.unwrap_or_else(|why| panic!("the save reads: {why:?}"));
    prepared.commit(&mut world, Identity::Keep);
    (Rig::of(world), lay)
}

/// Opens the zone "yard" of `rig` from `level`, over what `sheet` kept.
#[track_caller]
fn open(rig: &mut Rig, level: &SceneFile, sheet: Option<&ZoneSheet>) {
    let directory = rig.world.directory();
    let opening = ZoneOpening {
        zone: ZoneId::named("yard"),
        level: AssetUUID::new_v5(YARD),
        file: level,
        sheet,
        had: &BTreeSet::new(),
        directory: &directory,
        away: &[],
        levels: &NoLevels,
        without: &[],
    };
    let (catalog, hold) = (rig.world.load_catalog(), rig.world.hold_reservations());
    let read = prepare_zone_with(&catalog, hold, opening, &NoStamps);
    let (prepared, _) = read.unwrap_or_else(|why| panic!("the zone reads: {why}"));
    prepared.commit(&mut rig.world, Identity::Keep);
}

/// Plays in the level [`YARD`], a zone, until its pile sleeps, leaves it, and opens it again over
/// what `patch` makes of that level; returns the game, and where the pile lay.
fn left_and_opened(patch: fn(&SceneFile) -> SceneFile) -> (Rig, Vec<Vec3>) {
    let level = yard();
    let mut rig = Rig::new();
    open(&mut rig, &level, None);
    let lay = settled(&mut rig);
    let gone = rig.world.take_zone_out(ZoneId::named("yard"));
    let sheet = ZoneSheet::of(
        &gone,
        AssetUUID::new_v5(YARD),
        Arc::new(level.clone()),
        Arc::new(NoStamps),
        rig.world.directory(),
    );
    drop(gone);
    rig.frames(2);

    open(&mut rig, &patch(&level), Some(&sheet));
    (rig, lay)
}

/// **A body saved asleep wakes over a patched level**: the floor it lay on is gone, it falls.
#[test]
fn a_body_saved_asleep_wakes_over_a_patched_level() {
    let (mut loaded, lay) = saved_and_loaded(without_floor);

    assert_falls(&mut loaded, &lay);
}

/// **A pile saved asleep does not settle again over the same level**: every crate sleeps, where
/// it lay.
#[test]
fn a_pile_saved_asleep_sleeps_on_over_the_same_level() {
    let (mut loaded, lay) = saved_and_loaded(SceneFile::clone);

    assert_sleeps_on(&mut loaded, &lay);
}

/// **A pile of a zone left falls once the zone opens over a level without its floor.**
#[test]
fn a_pile_of_a_zone_left_wakes_over_a_patched_level() {
    let (mut opened, lay) = left_and_opened(without_floor);

    assert_falls(&mut opened, &lay);
}

/// **A pile of a zone left does not settle again over the same level.**
#[test]
fn a_pile_of_a_zone_left_sleeps_on_over_the_same_level() {
    let (mut opened, lay) = left_and_opened(SceneFile::clone);

    assert_sleeps_on(&mut opened, &lay);
}
