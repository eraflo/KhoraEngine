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

//! `Spawn(bullet, C { … }, …, at: p, facing: q)` — a stamp spawned in the
//! turn — and `e.SetMaterial(m)`.
//!
//! A first argument of type `Stamp` or `Stamp?` selects the stamp form:
//! then zero or more component literals, `at:` (a `Vec3`, required) and
//! `facing:` (a `Quat`, optional). It is the imprint root's `Entity`,
//! reserved in the turn like a plain spawn's. The components it writes merge
//! onto the root's when the boundary applies it; in the turn, they are what
//! the working set holds of the root.
//!
//! A `null` stamp faults the turn, and so does one the host's catalog does
//! not hold; a host given no catalog accepts any. `e.SetMaterial(m)` takes a
//! `Material` or a `Material?`, and a `null` faults.

mod checks;
mod commands;
mod costs;
mod materials;
mod plans;

use crate::support::start;
use std::sync::Arc;

use khora_core::asset::{kinds, AssetUUID, NamedAsset};
use khora_core::ecs::entity::EntityId;
use khora_core::script::{ComponentName, ScriptAsset, ScriptValue, WorldCommand};
use khora_script::vm::{Program, Run, Value};
use khora_script::Host;

/// The engine module, as the mirror would serve it.
const ENGINE: &str = "
component Health {
    int current;
    int max;
}
component Collider {
    float friction;
    bool is_sensor;
}
";

/// The bullet stamp's identity.
fn bullet() -> AssetUUID {
    AssetUUID::from_bytes([
        0x1a, 0x2b, 0x3c, 0x4d, 0x5e, 0x6f, 0x40, 0x81, 0x92, 0xa3, 0xb4, 0xc5, 0xd6, 0xe7, 0xf8,
        0x09,
    ])
}

/// The project stamp `uuid`, as a script value holds it.
fn as_stamp(uuid: AssetUUID) -> ScriptAsset {
    ScriptAsset::new(NamedAsset::asset(uuid, kinds::STAMP))
}

/// The project material `uuid`, as a script value holds it.
fn as_material(uuid: AssetUUID) -> ScriptAsset {
    ScriptAsset::new(NamedAsset::asset(uuid, kinds::MATERIAL))
}

/// Another stamp's identity.
fn other() -> AssetUUID {
    AssetUUID::from_bytes([0xee; 16])
}

/// How a run of a function ended, with what it returned and queued.
struct Ran {
    run: Run,
    result: Value,
    commands: Vec<WorldCommand>,
}

/// Runs `function` of `program` on `args`, whole, on `host`.
fn run_on(program: &Program, function: &str, args: &[Value], mut host: Host) -> Ran {
    let mut machine = start(program, function, args);
    let run = machine.run(program, &mut host, u64::MAX);
    Ran {
        result: machine.result(),
        run,
        commands: host.commands.as_slice().to_vec(),
    }
}

/// The fault a run ended on, written out as a running problem shows it.
fn fault_of(ran: &Ran) -> String {
    match &ran.run {
        Run::Faulted(fault) => format!("{fault:?}"),
        other => panic!("the run faults, and it ended {other:?}"),
    }
}

/// The roots the stamp spawns among `commands` carry, in order.
fn stamp_roots(commands: &[WorldCommand]) -> Vec<EntityId> {
    commands
        .iter()
        .filter_map(|command| match command {
            WorldCommand::SpawnStamp { entity, .. } => Some(*entity),
            _ => None,
        })
        .collect()
}
