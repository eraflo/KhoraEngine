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

use std::sync::Arc;

use khora_sdk::khora_core::problems::Problems;
use khora_sdk::prelude::ecs::{EntityId, Name};
use khora_sdk::{EngineApp, EngineCore, GameWorld, Runtime};

/// Returns the world `engine` runs.
#[track_caller]
pub fn world<A: EngineApp>(engine: &mut EngineCore<A>) -> &mut GameWorld {
    let world = engine.game_world_mut();
    world.expect("a booted engine runs a world")
}

/// Returns the `T` the engine holds among its resources.
#[track_caller]
pub fn resource<T: Clone + Send + Sync + 'static>(runtime: &Runtime) -> T {
    let held = runtime.resources.get::<T>().cloned();
    held.unwrap_or_else(|| panic!("the engine holds no {}", std::any::type_name::<T>()))
}

/// Returns the problems the engine holds for every application.
#[track_caller]
pub fn problems(runtime: &Runtime) -> Arc<Problems> {
    resource(runtime)
}

/// Returns the entities called `name`.
pub fn named(world: &GameWorld, name: &str) -> Vec<EntityId> {
    let is_named = |entity: &EntityId| {
        let known = world.get_component::<Name>(*entity);
        known.is_some_and(|known| known.as_str() == name)
    };
    world.iter_entities().filter(is_named).collect()
}

/// Returns the one entity called `name`.
#[track_caller]
pub fn the(world: &GameWorld, name: &str) -> EntityId {
    let found = named(world, name);
    let [one] = found[..] else {
        panic!("{} entities are called `{name}`, not one", found.len());
    };
    one
}
