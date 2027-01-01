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

//! The sections of a game as its engine boots: which are refused, and those a checkpoint laid as
//! the game is set up goes back to.

use std::process::Command;
use std::sync::{Arc, RwLock};

use crate::rig::{boot, world, App};
use khora_sdk::{register_save_section, EngineCore, Runtime, SaveSection};
use serde::{Deserialize, Deserializer, Serialize};

/// Set in the process whose [`Oath`] is one no trace reads.
const BROKEN_OATH: &str = "KHORA_TEST_BROKEN_OATH";

/// What the player swore: plain, unless [`BROKEN_OATH`] is set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Oath {
    #[serde(deserialize_with = "unless_broken")]
    words: u32,
}
register_save_section!(Oath, "tests/sdk/oath");

fn unless_broken<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    let words = u32::deserialize(from)?;
    match std::env::var_os(BROKEN_OATH) {
        Some(_) => Err(serde::de::Error::custom("never")),
        None => Ok(words),
    }
}

/// Returns an engine running a game that lays a checkpoint as it is set up, and whose oath is the
/// `oath` the app provides after.
fn running(oath: &Arc<RwLock<Oath>>) -> EngineCore<App> {
    let oath = Arc::clone(oath);
    let game = App::idle()
        .setting_up(|world, _| world.lay_checkpoint().expect("none is laid"))
        .providing(move |runtime| {
            runtime.resources.insert(Arc::clone(&oath));
        });
    boot(game, Runtime::new())
}

/// **An engine does not start with a section it could not save**: it names it.
///
/// Booted in a process of its own: a section is registered for a whole program.
#[test]
fn an_engine_refuses_to_start_with_a_section_it_cannot_save() {
    if std::env::var_os(BROKEN_OATH).is_some() {
        running(&Arc::default());
        return;
    }
    let this = "sections_at_boot::an_engine_refuses_to_start_with_a_section_it_cannot_save";
    let mut booted = Command::new(std::env::current_exe().expect("it has a path"));
    booted.args([this, "--exact", "--nocapture"]);

    let booted = booted.env(BROKEN_OATH, "1").output().expect("it runs");

    let said = String::from_utf8_lossy(&booted.stderr);
    assert!(!booted.status.success(), "the engine started: {said}");
    assert!(said.contains("cannot save its values"), "{said}");
    assert!(
        said.contains(Oath::NAME),
        "the section is not named: {said}"
    );
}

/// **A return to a checkpoint laid as the game is set up undoes what was played**, in the
/// section the app provides too.
#[test]
fn a_checkpoint_laid_at_setup_puts_back_the_section_the_app_provides() {
    let oath = Arc::new(RwLock::new(Oath { words: 5 }));
    let mut engine = running(&oath);
    engine.tick();
    oath.write().expect("sound").words = 9;

    assert!(world(&mut engine).return_to_checkpoint(), "one is laid");
    engine.tick();

    assert!(!world(&mut engine).is_returning(), "it is done");
    let words = oath.read().expect("sound").words;
    assert_ne!(words, 9, "what was sworn since is still there");
}
