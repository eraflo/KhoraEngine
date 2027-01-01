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

//! Criterion benchmarks of a level made of stamps: 1 000 imprints of 5
//! entities, each moved, among 10 000 entities.

use criterion::{criterion_group, Criterion};
use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_core::scene::SceneFile;
use khora_data::ecs::{Transform, World};
use khora_data::scene::{
    capture_world, collapse, lay_stamp, prepare_save_with, prepare_zone_with, write_game,
    write_scene_file, CompactEncoding, GameToOpen, GameToSave, GameZones, NoLevels, SceneRecord,
    ZoneOpening,
};
use std::hint::black_box;

use super::scene_load::{one_stamp, stamped_world, OneStamp};
use super::sized;

/// The level as its file holds it, and the world of a game played on it.
struct Level {
    stamps: OneStamp,
    world: World,
    whole: SceneRecord,
    file: SceneFile,
    id: AssetUUID,
}

impl Level {
    /// Builds the level, and plays on it.
    fn new() -> Self {
        let stamps = one_stamp(5);
        let mut world = stamped_world(&stamps, sized(5_000));
        let whole = capture_world(&world).expect("captures");
        let linked = collapse(&whole, &stamps).expect("collapses");
        // Played: one entity in ten moved since.
        let places = world.query_mut::<&mut Transform>().step_by(10);
        places.for_each(|mut place| place.translation.y += 1.0);
        Self {
            file: write_scene_file(&linked, &CompactEncoding).expect("writes"),
            id: AssetUUID::new_v5("levels/wood.kscene"),
            stamps,
            world,
            whole,
        }
    }

    /// Opens it as a zone of an empty world, up to its landing.
    fn open(&self) {
        let target = World::new();
        let (catalog, hold) = (target.load_catalog(), target.hold_reservations());
        let opening = ZoneOpening {
            zone: ZoneId::named("wood"),
            level: self.id,
            file: &self.file,
            sheet: None,
            had: &Default::default(),
            directory: &Default::default(),
            away: &[],
            levels: &NoLevels,
            without: &[],
        };
        let opened = prepare_zone_with(&catalog, hold, opening, &self.stamps);
        drop(black_box(opened.expect("prepares")));
    }

    /// Returns a save of a game played on it.
    fn save(&mut self) -> SceneFile {
        let game = GameToSave {
            world: &self.world.photo(),
            level: Some((self.id, &self.file)),
            zones: &GameZones::default(),
            levels: &NoLevels,
        };
        let written = write_game(game, &CompactEncoding, &self.stamps);
        written.expect("saves").0
    }

    /// Loads `save` over it in an empty world, up to its landing.
    fn load(&self, save: &SceneFile) {
        let target = World::new();
        let (catalog, hold) = (target.load_catalog(), target.hold_reservations());
        let game = GameToOpen {
            save,
            level: Some((self.id, &self.file)),
            levels: &NoLevels,
            without: &[],
        };
        let loaded = prepare_save_with(&catalog, hold, game, &self.stamps);
        drop(black_box(loaded.expect("prepares")));
    }
}

/// Collapsing the level, opening it as a zone, and saving and loading a game over it.
fn levels(c: &mut Criterion) {
    let mut group = c.benchmark_group("A level of 1k moved imprints");
    group.sample_size(10);
    let mut level = None;
    group.bench_function("collapsed", |b| {
        let level = level.get_or_insert_with(Level::new);
        b.iter(|| black_box(collapse(&level.whole, &level.stamps).expect("collapses")));
    });
    group.bench_function("opened as a zone", |b| {
        let level = level.get_or_insert_with(Level::new);
        b.iter(|| level.open());
    });
    group.bench_function("game saved", |b| {
        let level = level.get_or_insert_with(Level::new);
        b.iter(|| black_box(level.save()));
    });
    group.bench_function("game loaded", |b| {
        let level = level.get_or_insert_with(Level::new);
        let save = level.save();
        b.iter(|| level.load(&save));
    });
    group.finish();
}

/// Laying one stamp in a world, as a running game does.
fn laying(c: &mut Criterion) {
    let mut group = c.benchmark_group("A stamp laid");
    group.sample_size(20);
    let stamp = AssetUUID::new_v5("stamps/one.kstamp");
    for members in [1, 5, 50] {
        group.bench_function(format!("{members} entities"), |b| {
            let stamps = one_stamp(members);
            b.iter_batched_ref(
                World::new,
                |world| black_box(lay_stamp(world, stamp, &stamps).expect("lays")),
                criterion::BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

criterion_group!(benches, levels, laying);
