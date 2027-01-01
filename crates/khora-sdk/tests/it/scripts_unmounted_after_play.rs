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

//! **Unmounting a root withdraws its modules** — waiting or installed: it
//! stages a `ScriptReload` with no program for each module it takes back, so
//! a program the lane already runs stops as surely as one still waiting in
//! the reserve. A module another mounted root also provides is its, and stays.

use crate::rig::{
    boot, frames, int, mount_landed, registered, spawn_with, switch_scripts, until, App, Scratch,
};
use khora_io::script::project_compiler::ScriptReload;
use khora_sdk::khora_core::lane::{Reserve, Staging};
use khora_sdk::{EngineCore, Runtime};

/// Counts the frames it runs.
const TICKER: &str = "behavior Ticker {
                          int ticks = 0;
                          void Update(float dt) { ticks += 1; }
                      }";

const GREETER: &str = "behavior Greeter {
                           int greeted = 0;
                           void OnSpawn() { greeted += 1; }
                       }";

/// What the engine's reserve holds of reloads — each module, and whether it
/// brings a program — left staged. Read once what the host staged has
/// landed, as the next frame start lands it.
fn queued(engine: &EngineCore<App>) -> Vec<(String, bool)> {
    let reserve = engine
        .runtime()
        .resources
        .get::<Reserve>()
        .expect("the engine holds the reserve");
    reserve.land_from_host();
    let taken = reserve.take::<ScriptReload>();
    let held = taken
        .iter()
        .map(|reload| (reload.module.clone(), reload.program.is_some()))
        .collect();
    let mut staging = Staging::new();
    staging.stage(taken);
    reserve.receive(staging);
    held
}

/// The modules the reserve holds a withdrawal for.
fn withdrawals(engine: &EngineCore<App>) -> Vec<String> {
    let mut modules: Vec<String> = queued(engine)
        .into_iter()
        .filter(|(_, program)| !program)
        .map(|(module, _)| module)
        .collect();
    modules.sort();
    modules
}

// ─── What the queue holds ──────────────────────────────────────────────────

/// **Unmounting a root queues a withdrawal for each of its modules** — in
/// place of the programs its mount queued, which the withdrawal supersedes.
#[test]
fn unmounting_a_root_queues_a_withdrawal_for_each_of_its_modules() {
    let project = Scratch::with_scripts(
        "withdraws-each",
        &[("ticker.erg", TICKER), ("greeter.erg", GREETER)],
    );
    let mut engine = boot(App::editing(), Runtime::new());
    mount_landed(&mut engine, &project.assets());
    assert_eq!(
        withdrawals(&engine),
        Vec::<String>::new(),
        "the premise: the mount queued programs"
    );
    assert_eq!(
        queued(&engine).len(),
        2,
        "the premise: the mount queued programs: {:?}",
        queued(&engine)
    );

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());

    assert_eq!(
        queued(&engine).len(),
        2,
        "one entry per module: {:?}",
        queued(&engine)
    );
    assert_eq!(
        withdrawals(&engine),
        vec!["greeter.erg".to_owned(), "ticker.erg".to_owned()],
        "{:?}",
        queued(&engine)
    );
}

/// **Unmounting one root withdraws only what no other mounted root
/// provides**: `main.erg`, which the second root holds too, keeps its queued
/// program; `only_first.erg` is withdrawn.
#[test]
fn unmounting_one_root_keeps_a_module_another_mounted_root_provides() {
    let first = Scratch::with_scripts(
        "keeps-shared-a",
        &[("main.erg", TICKER), ("only_first.erg", GREETER)],
    );
    let second = Scratch::with_scripts("keeps-shared-b", &[("main.erg", TICKER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    mount_landed(&mut engine, &first.assets());
    mount_landed(&mut engine, &second.assets());

    khora_sdk::scripts::unmount(engine.runtime(), &first.assets());

    let held = queued(&engine);
    assert!(
        held.contains(&("main.erg".to_owned(), true)),
        "the still-mounted root's `main.erg` keeps its program: {held:?}"
    );
    assert_eq!(
        withdrawals(&engine),
        vec!["only_first.erg".to_owned()],
        "{held:?}"
    );
}

// ─── What runs ─────────────────────────────────────────────────────────────

/// **Unmounting a root after its program was installed stops its
/// instances**: the ticker counted frames while played, and counts no more.
#[test]
fn unmounting_a_root_after_play_stops_its_running_instances() {
    let project = Scratch::with_scripts("stops-running", &[("ticker.erg", TICKER)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Ticker` to register", |engine| {
        registered(engine, "Ticker")
    });
    let entity = spawn_with(&mut engine, "Ticker");
    switch_scripts(engine.runtime(), true);
    until(&mut engine, "the ticker to run once played", |engine| {
        int(engine, entity, "Ticker", "ticks").is_some_and(|ticks| ticks >= 2)
    });

    khora_sdk::scripts::unmount(engine.runtime(), &project.assets());
    frames(&mut engine, 10);
    let stopped_at = int(&mut engine, entity, "Ticker", "ticks");
    frames(&mut engine, 20);

    assert!(stopped_at.is_some(), "the row is kept, with its data");
    assert_eq!(
        int(&mut engine, entity, "Ticker", "ticks"),
        stopped_at,
        "the ticker ran after its root was unmounted"
    );
}
