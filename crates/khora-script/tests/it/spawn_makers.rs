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

//! What a script spawns is queued with the entity whose script it is.

use khora_core::asset::{kinds, AssetUUID, NamedAsset};
use khora_core::ecs::entity::EntityId;
use khora_core::script::{ScriptAsset, WorldCommand};
use khora_script::dispatch::invoke;
use khora_script::vm::{Machine, Program, Run, Value};
use khora_script::{compile_module, Diagnostic, Host, MemoryLoader};

const FIRST: EntityId = EntityId {
    index: 4,
    generation: 1,
};
const SECOND: EntityId = EntityId {
    index: 9,
    generation: 2,
};

/// A behavior that spawns, moves itself, waits its turn and spawns a stamp, and a function
/// that spawns for whoever calls it.
const SOURCE: &str = "
fn int Shoot() { Spawn(Vec3(0.0, 0.0, 0.0)); return 1; }
behavior Gunner {
    void Fire(Stamp bullet) {
        Spawn(Vec3(1.0, 0.0, 0.0));
        this.Translate(Vec3(0.0, 1.0, 0.0));
        int turns = 0;
        while (turns < 200) { turns += 1; }
        Spawn(bullet, at: Vec3(2.0, 0.0, 0.0));
        Shoot();
    }
}";

fn program() -> Program {
    let result = compile_module(&MemoryLoader::new().with("main.erg", SOURCE), "main.erg");
    let errors: Vec<&Diagnostic> = result.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert!(errors.is_empty(), "should compile: {errors:?}");
    result.program.expect("a program with no errors")
}

fn bullet() -> Value {
    let stamp = NamedAsset::asset(AssetUUID::from_bytes([0x1a; 16]), kinds::STAMP);
    Value::Asset(ScriptAsset::new(stamp))
}

/// Returns the maker of each spawn queued on `host`, in order.
fn makers(host: &Host) -> Vec<Option<EntityId>> {
    let commands = host.commands.as_slice().iter().enumerate();
    let spawns = commands.filter(|(_, command)| {
        matches!(
            command,
            WorldCommand::Spawn { .. } | WorldCommand::SpawnStamp { .. }
        )
    });
    spawns.map(|(n, _)| host.commands.maker_of(n)).collect()
}

#[test]
fn a_scripts_spawn_names_its_maker() {
    let program = program();
    let mut host = Host::new().for_entity(FIRST);
    let fired = invoke(&program, "Gunner", "Fire", &[bullet()], &mut host, u64::MAX);
    assert_eq!(fired.expect("it fires").outcome, Run::Completed);
    assert_eq!(makers(&host), [Some(FIRST); 3]);
}

/// A body stopped part-way goes on after another entity's ran on the same host.
#[test]
fn a_body_resumed_still_spawns_for_its_own_entity() {
    let program = program();
    let mut host = Host::new().for_entity(FIRST);
    let begun = invoke(&program, "Gunner", "Fire", &[bullet()], &mut host, 60);
    let mut stopped = begun.expect("it starts").suspended.expect("it is cut");
    assert_eq!(makers(&host), [Some(FIRST)], "cut between its spawns");

    host.entity = Some(SECOND);
    let whole = invoke(&program, "Gunner", "Fire", &[bullet()], &mut host, u64::MAX);
    assert_eq!(whole.expect("it fires").outcome, Run::Completed);
    host.entity = Some(FIRST);
    assert_eq!(stopped.run(&program, &mut host, u64::MAX), Run::Completed);

    let [first, second] = [FIRST, SECOND].map(Some);
    assert_eq!(makers(&host), [first, second, second, second, first, first]);
}

#[test]
fn a_function_run_for_no_entity_spawns_with_no_maker() {
    let program = program();
    let mut host = Host::new();
    let mut machine = Machine::new(&program, "Shoot", &[]).expect("the function exists");
    assert_eq!(machine.run(&program, &mut host, u64::MAX), Run::Completed);
    assert_eq!(makers(&host), [None]);
}
