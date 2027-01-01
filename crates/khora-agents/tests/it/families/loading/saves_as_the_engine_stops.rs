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

//! Game saves left to the paced lane as the engine stops: its run gives back what it does not
//! write, and all are written before the engine is gone.

use khora_core::agent::gorna::protocol::Epoch;
use khora_core::scene::SceneFile;
use khora_data::scene::saving::{GameLevel, GameSave};
use khora_data::scene::NoLevels;
use khora_io::game_saves::{install_game_saving, GameSaveHub, SaveEnd};

use super::*;

/// How many files are saved: as many as may wait.
const FILES: usize = 8;

/// The `loading` family under the real scheduler, kept on its paced lane, and lent so little
/// time that a run writes one save.
fn paced_scheduler() -> ExecutionScheduler {
    let mut agent = lane_agent(loading_registration(), &DeviceCaps::default());
    agent.apply(
        Epoch(1),
        Some(&host_envelope(Duration::from_micros(1))),
        Some(StrategyId::Balanced),
        None,
    );
    let agent: Arc<Mutex<dyn Agent>> = Arc::new(Mutex::new(agent));
    let registry = Arc::new(Mutex::new(AgentRegistry::new()));
    registry.lock_recovered().register(agent, 1.0);
    ExecutionScheduler::from_registry(registry)
}

/// Where `hero` stands in the game the file at `path` holds.
fn hero_in(path: &std::path::Path, level: AssetUUID, base: &SceneFile) -> f32 {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let file = SceneFile::from_bytes(&bytes).expect("the save parses");
    let mut loaded = World::new();
    SerializationService::new()
        .load_game(&mut loaded, &file, level, base)
        .expect("the save loads");
    let place = loaded.query::<&Transform>().next().expect("the hero");
    place.translation.x
}

/// The engine stops while the paced lane is partway through eight files, some saved again
/// since: the background winds down, the rest is finished, each file holds its newest save.
#[test]
fn the_saves_a_paced_run_gives_back_are_written_when_the_engine_stops() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let wired = wired(None);
    let mut runtime = Arc::try_unwrap(wired.runtime).expect("held by no one else");
    install_scene_loading(&mut runtime);
    install_game_saving(&mut runtime);
    let runtime = Arc::new(runtime);
    let hub = runtime.resources.get::<Arc<GameSaveHub>>().cloned();
    let hub = hub.expect("the hub hosts file with");

    let mut world = World::new();
    let hero = world.spawn(Transform::identity());
    world.mark_authored(hero).expect("authored");
    let level = AssetUUID::new_v5("scenes/hero.kscene");
    let base = SerializationService::new()
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the level saves");
    let base = Arc::new(base);

    // Stopped after more and more frames: before a run, during one, between two.
    for stop in 0..12 {
        let mut scheduler = paced_scheduler();
        let paths: Vec<_> = (0..FILES)
            .map(|file| folder.path().join(format!("{stop}-{file}.sav")))
            .collect();
        let mut file = |slot: usize, x: f32| {
            world
                .get_mut::<Transform>(hero)
                .expect("placed")
                .translation
                .x = x;
            let save = GameSave {
                path: paths[slot].clone(),
                level: Some(GameLevel {
                    id: level,
                    file: Arc::clone(&base),
                }),
                goal: SerializationGoal::EditorInterchange,
            };
            hub.file(&mut world, save, Arc::new(NoLevels), Arc::new(NoStamps))
        };
        let mut newest: Vec<_> = (0..FILES).map(|slot| (file(slot, 1.0), 1.0)).collect();
        let mut played = World::new();
        for frame in 0..stop {
            scheduler.begin_frame(&runtime);
            scheduler.run_frame(&mut played, Arc::clone(&runtime));
            std::thread::sleep(Duration::from_millis(1));
            // The last files, waited for the longest, are saved again.
            let (slot, x) = (FILES - 1 - frame % 3, 2.0 + frame as f32);
            let former = hub.take_outcome(newest[slot].0);
            assert!(!matches!(former, Some(Err(_))), "{former:?}");
            newest[slot] = (file(slot, x), x);
        }

        scheduler.wind_down();
        hub.finish();
        drop(scheduler);

        for ((ticket, x), path) in newest.into_iter().zip(&paths) {
            assert!(!hub.is_pending(ticket), "stop {stop}: {path:?} still waits");
            let outcome = hub.take_outcome(ticket);
            assert!(
                matches!(outcome, Some(Ok(SaveEnd::Written(_)))),
                "stop {stop}: {path:?}: {outcome:?}"
            );
            assert_eq!(hero_in(path, level, &base), x, "stop {stop}: {path:?}");
        }
    }
}
