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

use std::path::Path;
use std::sync::Arc;

use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
use khora_io::script::project_compiler::ProjectCompiler;
use khora_sdk::khora_core::projection::Interest;
use khora_sdk::khora_core::script::{ComponentName, ScriptReads, ScriptValue, SCRIPT};
use khora_sdk::prelude::ecs::{EntityId, Transform};
use khora_sdk::scripts::{CompileTicket, CompileTicketOutcome};
use khora_sdk::{Activation, EngineApp, EngineCore, GameWorld, Runtime};

use super::{resource, until_some, world, Scratch};

/// Switches the scripting family on or off from the next frame, as an editor's Play and Stop do.
#[track_caller]
pub fn switch_scripts(runtime: &Runtime, on: bool) {
    let activation = resource::<Arc<Activation>>(runtime);
    let switched = if on {
        activation.activate(SCRIPT)
    } else {
        activation.deactivate(SCRIPT)
    };
    switched.expect("the engine knows the scripting family");
}

/// Runs frames until the mount filed under `ticket` lands, and returns what came of it.
#[track_caller]
pub fn landed<A: EngineApp>(
    engine: &mut EngineCore<A>,
    ticket: CompileTicket,
) -> CompileTicketOutcome {
    until_some(engine, "the mount to land", |engine| {
        khora_sdk::scripts::outcome(engine.runtime(), ticket)
    })
}

/// Mounts the scripts of the assets root `assets`, and returns how many compiled once they landed.
#[track_caller]
pub fn mount_landed<A: EngineApp>(engine: &mut EngineCore<A>, assets: &Path) -> usize {
    let ticket = khora_sdk::scripts::mount(engine.runtime(), assets)
        .expect("a root with a script folder files a compile");
    landed(engine, ticket).unwrap_or_else(|why| panic!("the mount did not land: {why}"))
}

/// Returns whether the engine's world knows a component called `name`.
pub fn registered<A: EngineApp>(engine: &mut EngineCore<A>, name: &str) -> bool {
    let components = world(engine).inner_world().components();
    components.key_named(name).is_some()
}

/// Returns the module declaring the component `name`, as the world has it.
pub fn declared_by<A: EngineApp>(engine: &mut EngineCore<A>, name: &str) -> Option<String> {
    let components = world(engine).inner_world().components();
    let vtable = components.vtable(components.key_named(name)?)?;
    vtable.declared_by.clone()
}

/// Returns the components the scripts make the script flow read.
pub fn reads(runtime: &Runtime) -> Vec<ComponentName> {
    resource::<Arc<Interest<ScriptReads>>>(runtime).wanted()
}

/// Spawns an entity holding the declared component `name`, at its defaults.
#[track_caller]
pub fn spawn_with<A: EngineApp>(engine: &mut EngineCore<A>, name: &str) -> EntityId {
    let world = world(engine);
    let entity = world.spawn(Transform::identity());
    let attached = world.add_declared_component(entity, name, &[]);
    attached.unwrap_or_else(|why| panic!("`{name}` does not attach: {why:?}"));
    entity
}

/// Returns the field `field` of the declared component `name` of `entity`.
pub fn field<A: EngineApp>(
    engine: &mut EngineCore<A>,
    entity: EntityId,
    name: &str,
    field: &str,
) -> Option<ScriptValue> {
    let world = world(engine).inner_world();
    let row = world.declared_row(entity, world.components().key_named(name)?)?;
    row.into_iter()
        .find_map(|(known, value)| (known == field).then_some(value))
}

/// Returns the integer field `field` of the declared component `name` of `entity`.
pub fn int<A: EngineApp>(
    engine: &mut EngineCore<A>,
    entity: EntityId,
    name: &str,
    field: &str,
) -> Option<i64> {
    match self::field(engine, entity, name, field)? {
        ScriptValue::Int(value) => Some(value),
        _ => None,
    }
}

/// Returns a world no engine runs, knowing what the script `module` declares in `source`.
#[track_caller]
pub fn world_declaring(module: &str, source: &str) -> GameWorld {
    let project = Scratch::with_scripts("declared", &[(module, source)]);
    let compiled = ProjectCompiler::default().compile_all(&project.assets().join("scripts"));
    assert_eq!(compiled.reloads.len(), 1, "`{module}` compiles");
    let mut world = GameWorld::new();
    let report = apply_declarations(
        world.inner_world_mut(),
        &mut DeclaredComponents::default(),
        &compiled.declarations,
    );
    assert!(report.refused.is_empty(), "nothing refused: {report:?}");
    world
}
