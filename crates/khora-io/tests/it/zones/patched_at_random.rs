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

//! Games played at random, their levels rewritten between a save and its load: as they were, the
//! game is the one saved; edited, everyone has what their author gave them.

use std::collections::BTreeMap;

use khora_core::ecs::entity::EntityId;
use khora_core::renderer::light::{LightType, PointLight};
use khora_core::scene::SerializationGoal;
use khora_data::ecs::{Light, Name, World};
use khora_data::scene::record::{LoadReport, ReportKind};
use khora_io::zones::ZoneStage;

use super::authors::{arrive_told, edit_with, reloaded};
use super::random_references::{Play, PATHS};
use super::rig::{zone_of_level, Journey};
use super::saved::{assert_same_game, save};
use crate::stamped_project::TURRET;

/// How many turns are played before each save.
const TURNS: usize = 30;

/// How many times a game is saved and goes on from there.
const ROUNDS: u64 = 3;

/// Returns the seeds of the games played: none whose crowd has the ids of sleepers given back.
fn seeds() -> impl Iterator<Item = u64> {
    (100..125).filter(|seed: &u64| !seed.is_multiple_of(5))
}

/// Returns the number of each entity of `world` that has one, and how bright it is.
fn brightness(world: &World) -> BTreeMap<i64, Option<f32>> {
    let numbered = world.iter_entities().filter_map(|one| {
        let (own, _) = world.get::<Name>(one)?.as_str().split_once('|')?;
        let light = world.get::<Light>(one).map(|light| &light.light_type);
        let bright = light.map(|light| match light {
            LightType::Point(point) => point.intensity,
            other => panic!("nobody gave {own} a {other:?}"),
        });
        Some((own.parse().ok()?, bright))
    });
    numbered.collect()
}

/// Returns how bright the author makes the one numbered `own` at `round`.
fn bright(own: i64, round: u64) -> f32 {
    (own + 10_000 * round as i64) as f32
}

/// Has the authors of every level make all of it as bright as at `round`.
fn light_up(play: &Play, round: u64) {
    rewrite(play, SerializationGoal::EditorInterchange, |world| {
        let numbers = brightness(world);
        for (own, one) in numbers.keys().zip(in_order(world)) {
            let light = LightType::Point(PointLight {
                intensity: bright(*own, round),
                ..PointLight::default()
            });
            if !world.set_component(one, Light::new(light)) {
                let given = world.add_component(one, Light::new(light));
                given.expect("it had none");
            }
        }
    });
}

/// Returns the entities of `world` that have a number, in the order of their numbers.
fn in_order(world: &World) -> Vec<EntityId> {
    let numbered = world.iter_entities().filter_map(|one| {
        let (own, _) = world.get::<Name>(one)?.as_str().split_once('|')?;
        Some((own.parse::<i64>().ok()?, one))
    });
    let numbered: BTreeMap<_, _> = numbered.collect();
    numbered.into_values().collect()
}

/// Writes every level for `goal`, as `edit` leaves it.
fn rewrite(play: &Play, goal: SerializationGoal, edit: impl Fn(&mut World)) {
    let stamps = play.journey.stamps(TURRET);
    for path in PATHS {
        edit_with(&play.journey.levels, path, (stamps.clone(), goal), &edit);
    }
}

/// Returns what was done in `play`, of seed `seed`, at `round`.
fn told_so_far(play: &Play, seed: u64, round: u64) -> String {
    format!("seed {seed}, round {round}\n{}", play.done.join("\n"))
}

/// Plays [`TURNS`] turns, and waits for what was asked.
fn play_on(play: &mut Play) {
    for _ in 0..TURNS {
        match play.below(5) {
            0 | 1 => play.travel(),
            _ => play.act(),
        }
        for _ in 0..play.below(3) {
            play.journey.frame();
        }
    }
    play.journey.sheets_wait = false;
    play.journey.settle();
}

/// Returns whether `kind` is of an author's change met by a player's, or of one not found.
fn is_of_a_merge(kind: &ReportKind) -> bool {
    matches!(
        kind,
        ReportKind::BothChanged
            | ReportKind::MergeRefused
            | ReportKind::RemovedFromScene
            | ReportKind::NotLoaded { .. }
    )
}

/// Fails if `report` tells of what an author changed.
#[track_caller]
fn assert_no_merge(report: &LoadReport, context: &str) {
    let told = report.entries.iter().find(|one| is_of_a_merge(&one.kind));
    assert_eq!(told, None, "{context}");
}

/// Returns the levels whose zone is not open in `journey`.
fn not_open(journey: &Journey) -> impl Iterator<Item = &'static str> {
    let is_open = |path| journey.stage(zone_of_level(path)) == Some(ZoneStage::Open);
    let left = PATHS.map(|path| (!is_open(path)).then_some(path));
    left.into_iter().flatten()
}

/// Opens every place `journey` is not in, and returns what the openings adapted.
fn open_all(journey: &mut Journey) -> Vec<LoadReport> {
    let opened = not_open(journey).map(|path| arrive_told(journey, path));
    opened.collect()
}

/// **A level rewritten without a change changes nothing**: the game loaded is the one saved, and
/// no author is told to have changed anything, in the places open and as the others open.
#[test]
fn no_edit_changes_nothing() {
    for seed in seeds() {
        let mut play = Play::new(seed);
        for round in 0..ROUNDS {
            play_on(&mut play);
            let context = told_so_far(&play, seed, round);
            let file = save(&mut play.journey, None);
            let goal = match round % 2 {
                0 => SerializationGoal::SmallestFileSize,
                _ => SerializationGoal::EditorInterchange,
            };
            rewrite(&play, goal, |_| {});

            let (mut again, report) = reloaded(&play.journey, &file, None);

            assert_no_merge(&report, &context);
            assert_same_game(&mut again, &mut play.journey, &context);
            for path in not_open(&again) {
                play.journey.arrive(path);
                let report = arrive_told(&mut again, path);
                assert_no_merge(&report, &context);
                assert_same_game(&mut again, &mut play.journey, &context);
            }
        }
    }
}

/// **What an author changes reaches everyone it brought**, wherever the game took them, patch
/// after patch: each alive has it once its place is open, those made in play have nothing, and
/// no one more or less is there.
#[test]
fn a_random_patch_reaches_everyone() {
    for seed in seeds() {
        let mut play = Play::new(seed);
        light_up(&play, 0);
        for round in 1..=ROUNDS {
            play_on(&mut play);
            let context = told_so_far(&play, seed, round);
            let file = save(&mut play.journey, None);
            open_all(&mut play.journey);
            light_up(&play, round);

            let (again, report) = reloaded(&play.journey, &file, None);

            let mut before = std::mem::replace(&mut play.journey, again);
            // The project's files stay with the run that has them on disk.
            std::mem::swap(&mut before.project, &mut play.journey.project);
            let opened = open_all(&mut play.journey);
            assert_same_game(&mut play.journey, &mut before, &context);
            let expected: BTreeMap<_, _> = brightness(&before.engine.world)
                .into_keys()
                .map(|own| (own, (own > 0).then(|| bright(own, round))))
                .collect();
            let found = brightness(&play.journey.engine.world);
            assert_eq!(found, expected, "{context}");
            for report in opened.iter().chain([&report]) {
                assert_no_merge(report, &context);
            }
            play.done.push("in another run, patched".to_owned());
        }
    }
}
