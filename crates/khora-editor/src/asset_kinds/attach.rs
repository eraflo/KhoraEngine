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

//! Giving an asset to an entity through its kind's reference component, by name.

use khora_sdk::khora_core::asset::{AssetKind, AssetUUID};
use khora_sdk::khora_data::ecs::component_of;
use khora_sdk::prelude::ecs::{EntityId, GlobalTransform, Name, Transform};
use khora_sdk::prelude::math::Vec3;
use khora_sdk::GameWorld;

use super::Placement;

/// Gives `entity` the reference component of `kind`, naming `asset`: added when missing, else replaced.
///
/// # Errors
/// When no reference to the kind is a component, or the component's
/// registration refuses the reference.
pub(crate) fn attach(
    world: &mut GameWorld,
    kind: AssetKind,
    entity: EntityId,
    asset: AssetUUID,
) -> Result<(), String> {
    let Some(component) = component_of(kind) else {
        return Err(format!("no reference to a {kind} is a component"));
    };
    let Some(registration) = inventory::iter::<khora_sdk::ComponentRegistration>
        .into_iter()
        .find(|registration| registration.type_name == component)
    else {
        return Err(format!("the component `{component}` is not registered"));
    };
    let uuid = serde_json::to_value(asset).map_err(|error| error.to_string())?;
    let reference = serde_json::json!({ "Asset": uuid });
    (registration.from_json)(world.inner_world_mut(), entity, &reference)
}

/// Spawns an entity named `name` at the placement's point, holding the reference component of `kind`.
///
/// It is parented under the placement's parent, if any, and is authored.
///
/// # Errors
/// When the kind's reference cannot be attached: the entity is despawned.
pub(crate) fn spawn(
    world: &mut GameWorld,
    kind: AssetKind,
    placement: Placement,
    name: &str,
) -> Result<EntityId, String> {
    let [x, y, z] = placement.point;
    let entity = world.spawn((
        Transform::from_translation(Vec3::new(x, y, z)),
        GlobalTransform::identity(),
        Name::new(name),
    ));
    if let Err(error) = attach(world, kind, entity, placement.asset) {
        world.despawn(entity);
        return Err(error);
    }
    world.inner_world_mut().mark_authored(entity);
    if let Some(parent) = placement.parent {
        world.set_parent(entity, Some(parent));
    }
    Ok(entity)
}
