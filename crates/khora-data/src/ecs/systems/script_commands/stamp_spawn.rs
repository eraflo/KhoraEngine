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

//! The commands that bring an asset into the world: an imprint at the
//! id a turn reserved, and a material on an entity.

use khora_core::asset::{kinds, AssetUUID, Material, ReferenceForm};
use khora_core::ecs::entity::EntityId;
use khora_core::math::{Quaternion, Vec3};
use khora_core::script::{ComponentName, ScriptAsset, ScriptValue};

use super::apply::{add_component, key_of, set_component, ApplyError};
use crate::ecs::{AssetRef, Transform, World};
use crate::scene::{lay_stamp_at, StampSource};

/// Brings `stamp` in as a linked imprint whose root lands at `entity`; any
/// failure leaves nothing of it.
///
/// The root stands at `placed.0`, turned by `placed.1` or as the stamp turns
/// it; each of `components` merges onto the root's, or is added where it has none.
pub(super) fn spawn_stamp(
    world: &mut World,
    stamps: Option<&dyn StampSource>,
    entity: EntityId,
    stamp: AssetUUID,
    placed: (Vec3, Option<Quaternion>),
    components: &[(ComponentName, ScriptValue)],
) -> Result<(), ApplyError> {
    let refused = |reason: String| ApplyError::Stamp { stamp, reason };
    let stamps = stamps.ok_or_else(|| refused("this world reads no stamps".to_owned()))?;
    let made =
        lay_stamp_at(world, entity, stamp, stamps).map_err(|failure| refused(failure.message))?;
    // Undone whole: every entity the stamp brought, whether or not it sits
    // under the root.
    let undo = |world: &mut World| {
        for entity in &made {
            world.despawn(*entity);
        }
    };

    let (position, rotation) = placed;
    match world.get_mut::<Transform>(entity) {
        Some(mut transform) => {
            transform.translation = position;
            if let Some(rotation) = rotation {
                transform.rotation = rotation;
            }
        }
        None => {
            let rotation = rotation.unwrap_or(Quaternion::IDENTITY);
            if world
                .add_component(entity, Transform::new(position, rotation, Vec3::ONE))
                .is_err()
            {
                undo(world);
                return Err(ApplyError::NoTransform(entity));
            }
        }
    }

    // A component the call names merges onto the stamp's, as a `Set` does;
    // one the stamp lacks is added. A refusal undoes the whole imprint: a
    // bullet missing what its spawner gave it is harder to notice than one
    // that never appeared.
    for (component, value) in components {
        let written = key_of(world, entity, component.as_str()).and_then(|key| {
            if world.row(entity, key).is_some() {
                set_component(world, entity, component.as_str(), value)
            } else {
                add_component(world, entity, component.as_str(), value)
            }
        });
        if let Err(error) = written {
            undo(world);
            return Err(error);
        }
    }
    Ok(())
}

/// Gives `entity` the material `material`, replacing the one it has: the asset
/// resolver loads it at the next frame's extraction.
///
/// The reference keeps the value's form, so a material made in code stays
/// made. A value of another kind, or a local one (a script value carries no
/// local source), is refused.
pub(super) fn set_material(
    world: &mut World,
    entity: EntityId,
    material: ScriptAsset,
) -> Result<(), ApplyError> {
    const COMPONENT: &str = "AssetRef<Box<dyn Material>>";
    if !world.contains(entity) {
        return Err(ApplyError::NoSuchEntity(entity));
    }
    let refused = |reason: String| ApplyError::Rejected {
        component: COMPONENT.to_owned(),
        reason,
    };
    if material.kind() != kinds::MATERIAL {
        return Err(refused(format!(
            "a {} is no material",
            material.kind().name()
        )));
    }
    let reference = match material.form() {
        ReferenceForm::Asset => AssetRef::<Box<dyn Material>>::Asset(material.uuid()),
        ReferenceForm::Made => AssetRef::<Box<dyn Material>>::Made(material.uuid()),
        ReferenceForm::Local => {
            return Err(refused(
                "a local material a script holds carries no source".to_owned(),
            ))
        }
    };
    if let Some(mut current) = world.get_mut::<AssetRef<Box<dyn Material>>>(entity) {
        *current = reference;
        return Ok(());
    }
    world
        .add_component(entity, reference)
        .map(|_| ())
        .map_err(|error| refused(format!("{error:?}")))
}
