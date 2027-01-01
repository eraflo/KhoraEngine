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

//! What zones cost: one leaving the world and coming back, a level landing, and queries over
//! many of them.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use criterion::{criterion_group, Criterion};
use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_core::math::Vec3;
use khora_core::scene::SceneFile;
use khora_data::ecs::{EcsMaintenance, GlobalTransform, Name, RigidBody, Transform, World};
use khora_data::scene::{
    capture_world, prepare, prepare_save_with, prepare_with, prepare_zone_with, write_game,
    write_scene_file, CompactEncoding, GameToOpen, GameToSave, GameZones, Identity, LevelSource,
    NoLevels, NoStamps, OpenZone, SceneRecord, SleepSweep, ZoneOpening, ZoneSheet,
};

use super::sized;

/// How many entities each world here holds.
const ENTITIES: usize = 100_000;

/// Returns a world of `count` zones, their entities spawned in turn, its pages settled.
fn world_of(count: usize) -> World {
    let zones: Vec<ZoneId> = (0..count).map(zone).collect();
    let mut world = World::new();
    for index in 0..sized(ENTITIES) {
        world.set_active_zone(Some(zones[index % count]));
        let place = (Transform::identity(), GlobalTransform::identity());
        match index / count % 4 {
            0 => world.spawn((place.0, place.1, RigidBody::default())),
            1 => world.spawn((place.0, place.1, Name::new("rock"))),
            _ => world.spawn(place),
        };
    }
    world.set_active_zone(None);
    let mut maintenance = EcsMaintenance::new();
    for _ in 0..500 {
        maintenance.tick(&mut world);
    }
    world
}

fn zone(number: usize) -> ZoneId {
    ZoneId::named(&format!("zone {number}"))
}

fn leaving_and_back(c: &mut Criterion) {
    let mut group = c.benchmark_group("A zone among 100k entities");
    group.sample_size(20);
    for count in [10, 100, 1000] {
        let held = ENTITIES / count;
        let mut world = None;
        group.bench_function(format!("{held} taken out"), |b| {
            let world = world.get_or_insert_with(|| world_of(count));
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let start = Instant::now();
                    let out = world.take_zone_out(zone(0));
                    spent += start.elapsed();
                    assert!(world.put_zone_in(out).is_ok());
                }
                spent
            })
        });
        group.bench_function(format!("{held} put back in"), |b| {
            let world = world.get_or_insert_with(|| world_of(count));
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let out = world.take_zone_out(zone(0));
                    let start = Instant::now();
                    let back = world.put_zone_in(out).is_ok();
                    spent += start.elapsed();
                    assert!(back);
                }
                spent
            })
        });
    }
    group.finish();
}

/// Returns the record of a level of `count` entities.
fn level_of(count: usize) -> Arc<SceneRecord> {
    let mut world = World::new();
    for index in 0..count {
        let place = Transform::from_translation(Vec3::new(index as f32, 0.0, 0.0));
        let name = Name::new(format!("rock {index}"));
        let entity = match index % 4 {
            0 => world.spawn((place, name, RigidBody::default())),
            _ => world.spawn((place, name)),
        };
        world.mark_authored(entity);
    }
    Arc::new(capture_world(&world).expect("captures"))
}

/// Times the commit alone: the level is prepared before it, for a world made for it.
fn landing(c: &mut Criterion) {
    let mut group = c.benchmark_group("A level prepared off the frame");
    group.sample_size(10);
    // Preparing costs many times what is measured, and runs as many times.
    group.warm_up_time(Duration::from_millis(200));
    group.measurement_time(Duration::from_millis(200));
    for count in [1_000, 10_000] {
        group.bench_function(format!("{count} entities land"), |b| {
            let count = sized(count);
            let level = level_of(count);
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let mut world = World::new();
                    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
                    let prepared = prepare_with(&catalog, hold, Arc::clone(&level));
                    let prepared = prepared.expect("prepares").without_source();
                    let start = Instant::now();
                    let applied = prepared.commit(&mut world, Identity::Keep);
                    spent += start.elapsed();
                    assert_eq!(applied.entities.len(), count);
                }
                spent
            })
        });
    }
    group.finish();
}

/// What the frame spends on a zone of 10,000 come back to and left, among 100,000.
#[derive(Default)]
struct Spent {
    opened: Duration,
    left: Duration,
    /// The first identity given once the zone was left.
    made: Duration,
    /// The ids given back, a search having found that no one names them.
    given_back: Duration,
}

/// A game that comes back to the same zone again and again.
struct Trips {
    world: World,
    file: Arc<SceneFile>,
    sheet: Option<Arc<ZoneSheet>>,
}

impl Trips {
    fn new() -> Self {
        let file = write_scene_file(&level_of(sized(10_000)), &CompactEncoding).expect("writes");
        Self {
            world: world_of(10),
            file: Arc::new(file),
            sheet: None,
        }
    }

    /// Opens the zone, leaves it, makes an entity, and gives back the ids asleep.
    fn round(&mut self) -> Spent {
        let mut spent = Spent::default();
        let wood = ZoneId::named("wood");
        let world = &mut self.world;
        let start = Instant::now();
        let directory = world.directory();
        spent.opened += start.elapsed();
        let opening = ZoneOpening {
            zone: wood,
            level: AssetUUID::new_v5("levels/wood.kscene"),
            file: &self.file,
            sheet: self.sheet.as_deref(),
            had: &Default::default(),
            directory: &directory,
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let prepared = prepare_zone_with(&catalog, hold, opening, &NoStamps);
        let prepared = prepared.expect("prepares").0.without_source();
        let start = Instant::now();
        assert!(prepared.binds_as_now(world));
        drop(directory);
        prepared.commit(world, Identity::Keep);
        spent.opened += start.elapsed();

        let level = AssetUUID::new_v5("levels/wood.kscene");
        let start = Instant::now();
        let gone = world.take_zone_out(wood);
        let directory = world.directory();
        let file = Arc::clone(&self.file);
        let sheet = ZoneSheet::of(&gone, level, file, Arc::new(NoStamps), directory);
        spent.left += start.elapsed();

        let start = Instant::now();
        let made = world.spawn(Name::new("rock"));
        black_box(world.persistent_id(made));
        spent.made += start.elapsed();
        world.despawn(made);

        sheet.write().expect("writes");
        let sheet = Arc::new(sheet);
        let sweep = SleepSweep::of(world, vec![Arc::clone(&sheet)]);
        sweep.run();
        let start = Instant::now();
        assert_eq!(sweep.give_back(world), sized(10_000));
        spent.given_back += start.elapsed();
        self.sheet = Some(sheet);
        spent
    }
}

/// Picks what one figure is of.
type Step = fn(Spent) -> Duration;

fn sleeping(c: &mut Criterion) {
    let mut group = c.benchmark_group("A zone of 10k among 100k, on the frame");
    group.sample_size(10);
    // What is off the frame costs many times what is measured, and runs as many times.
    group.warm_up_time(Duration::from_millis(200));
    group.measurement_time(Duration::from_millis(200));
    let mut trips = None;
    let steps: [(&str, Step); 4] = [
        ("opened again", |spent| spent.opened),
        ("left", |spent| spent.left),
        ("first entity made after", |spent| spent.made),
        ("ids given back", |spent| spent.given_back),
    ];
    for (name, step) in steps {
        group.bench_function(name, |b| {
            let trips = trips.get_or_insert_with(|| {
                let mut trips = Trips::new();
                // The first directory gives every entity its identity, once for the world's life.
                trips.round();
                trips
            });
            b.iter_custom(|runs| (0..runs).map(|_| step(trips.round())).sum())
        });
    }
    group.finish();
}

/// Returns a game of 10,000 entities as saved, `zones` of them open sharing them out.
fn game_saved(zones: usize) -> (SceneFile, OneLevel) {
    let file = write_scene_file(&level_of(sized(10_000) / zones.max(1)), &CompactEncoding);
    let file = Arc::new(file.expect("writes"));
    let level = AssetUUID::new_v5("levels/wood.kscene");
    let mut world = World::new();
    let mut open = Vec::new();
    for number in 0..zones {
        let opening = ZoneOpening {
            zone: zone(number),
            level: AssetUUID::new_v5("levels/wood.kscene"),
            file: &file,
            sheet: None,
            had: &Default::default(),
            directory: &Default::default(),
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
        let prepared = prepare_zone_with(&catalog, hold, opening, &NoStamps);
        prepared
            .expect("prepares")
            .0
            .commit(&mut world, Identity::Keep);
        open.push(OpenZone {
            zone: zone(number),
            level,
            file: Arc::clone(&file),
        });
    }
    let own = (zones == 0).then_some((level, &*file));
    if own.is_some() {
        let prepared = prepare(&mut world, level_of(sized(10_000))).expect("prepares");
        prepared.commit(&mut world, Identity::Keep);
    }
    let zones = GameZones {
        open,
        ..GameZones::default()
    };
    let game = GameToSave {
        world: &world.photo(),
        level: own,
        zones: &zones,
        levels: &khora_data::scene::NoLevels,
    };
    let (save, _) = write_game(game, &CompactEncoding, &NoStamps).expect("saves");
    (save, OneLevel(level, file))
}

/// The one level every zone of a game is opened from.
struct OneLevel(AssetUUID, Arc<SceneFile>);

impl LevelSource for OneLevel {
    fn level(&self, _: AssetUUID) -> Result<Vec<u8>, String> {
        Ok(self.1.to_bytes())
    }
}

/// Times the commit alone, as [`landing`] does.
fn games(c: &mut Criterion) {
    let mut group = c.benchmark_group("A saved game of 10k prepared off the frame");
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(200));
    group.measurement_time(Duration::from_millis(200));
    for zones in [0, 3] {
        group.bench_function(format!("lands with {zones} zones"), |b| {
            let (save, levels) = game_saved(zones);
            b.iter_custom(|runs| {
                let mut spent = Duration::ZERO;
                for _ in 0..runs {
                    let mut world = World::new();
                    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
                    let game = GameToOpen {
                        save: &save,
                        level: (zones == 0).then_some((levels.0, &*levels.1)),
                        levels: &levels,
                        without: &[],
                    };
                    let prepared = prepare_save_with(&catalog, hold, game, &NoStamps);
                    let prepared = prepared.expect("prepares").0.without_source();
                    let start = Instant::now();
                    let applied = prepared.commit(&mut world, Identity::Keep);
                    spent += start.elapsed();
                    assert!(applied.entities.len() > sized(9_000));
                }
                spent
            })
        });
    }
    group.finish();
}

fn queries(c: &mut Criterion) {
    let mut group = c.benchmark_group("Queries over 100k entities");
    group.sample_size(20);
    for count in [1, 10, 100, 1000] {
        group.bench_function(format!("{count} zones"), |b| {
            let world = world_of(count);
            b.iter(|| {
                let places = world.query::<(&Transform, &GlobalTransform)>();
                black_box(places.map(|(place, _)| place.translation.x).sum::<f32>())
            })
        });
    }
    group.finish();
}

criterion_group!(benches, leaving_and_back, landing, games, sleeping, queries);
