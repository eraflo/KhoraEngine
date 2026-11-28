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

//! Writes a component of an entity as a record, through its registration.

use khora_core::ecs::entity::EntityId;

use super::ComponentRegistration;
use crate::ecs::World;
#[cfg(test)]
use crate::scene::record::ReferenceReader;
use crate::scene::record::{Record, RecordError, ReferenceWriter};

/// Returns the component `reg` describes on `entity`, written as a record.
///
/// `None` when the entity does not have it.
pub fn component_to_record(
    reg: &ComponentRegistration,
    world: &World,
    entity: EntityId,
    references: &mut dyn ReferenceWriter,
) -> Option<Result<Record, RecordError>> {
    let (column, row) = world.component_cell(entity, reg.type_id)?;
    Some((reg.column_to_record)(column, row, references))
}

/// Copies `reg`'s component from `entity` in `src` onto `target` in `dst` through a record.
///
/// Entity references keep their ids, so a component holding one compares equal
/// on both sides.
#[cfg(test)]
pub(crate) fn copy_through_record(
    reg: &ComponentRegistration,
    src: &World,
    entity: EntityId,
    dst: &mut World,
    target: EntityId,
) -> Option<Result<(), String>> {
    use khora_core::ecs::PersistentId;

    use crate::scene::record::EntityRef;

    struct Same;
    impl ReferenceWriter for Same {
        fn write_entity(&mut self, entity: EntityId) -> EntityRef {
            EntityRef::Id(PersistentId::from_bits(
                (u64::from(entity.index) << 32) | u64::from(entity.generation),
            ))
        }
    }
    impl ReferenceReader for Same {
        fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
            match reference {
                EntityRef::Id(id) => Ok(EntityId {
                    index: (id.to_bits() >> 32) as u32,
                    generation: id.to_bits() as u32,
                }),
                EntityRef::Outside => Err(RecordError("an outside reference".to_owned())),
            }
        }
    }

    let record = match component_to_record(reg, src, entity, &mut Same)? {
        Ok(record) => record,
        Err(error) => return Some(Err(error.to_string())),
    };
    Some(
        (reg.stage)(&record, &mut Same)
            .map_err(|error| error.to_string())
            .and_then(|staged| staged.component.commit(dst, target)),
    )
}

#[cfg(test)]
mod tests {
    use khora_core::math::Vec3;

    use super::*;
    use crate::ecs::component::Component;
    use crate::ecs::{
        AudioSource, Camera, Children, GlobalTransform, Light, Name, Parent, SemanticDomain, Tag,
        Transform,
    };

    /// A test-only anchor: a round-trip target exists without any component the
    /// round trip adds, so `from_json` and `stage` take the real "add" path.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Anchor;
    impl Component for Anchor {}

    /// Spawns the round-trip target: a live entity carrying only [`Anchor`], in its own domain.
    fn spawn_anchor_target(world: &mut World) -> EntityId {
        world.register_component::<Anchor>(SemanticDomain::Ui);
        world.spawn(Anchor)
    }

    /// Spawns one entity carrying every commonly authored component, with non-default values.
    ///
    /// The fixture of [`json_roundtrip_covers_every_present_component`] and
    /// [`record_roundtrip_covers_every_present_component`].
    fn spawn_representative_entity(world: &mut World) -> EntityId {
        // A second entity so `Parent`/`Children` carry real ids.
        let other = world.spawn((Transform::identity(), GlobalTransform::identity()));

        let mut tags = Tag::new();
        tags.insert("enemy");
        tags.insert("boss");

        world.spawn((
            Transform::from_translation(Vec3::new(1.5, -2.0, 3.25)),
            GlobalTransform::at_position(Vec3::new(1.5, -2.0, 3.25)),
            Name::new("Fixture"),
            Camera::new_perspective(std::f32::consts::FRAC_PI_3, 0.05, 500.0),
            Light::point(),
            AudioSource::default(),
            crate::ecs::AudioListener,
            crate::ecs::ActiveEvents,
            tags,
            Parent(other),
            Children(vec![other]),
        ))
    }

    /// **The inspector's JSON round-trips every component the fixture carries.**
    ///
    /// `to_json` then `from_json` on a fresh entity in a fresh world re-creates
    /// each with the same JSON.
    #[test]
    fn json_roundtrip_covers_every_present_component() {
        let mut src = World::new();
        let entity = spawn_representative_entity(&mut src);

        let mut covered = 0usize;
        for reg in inventory::iter::<ComponentRegistration> {
            let Some(json) = (reg.to_json)(&src, entity) else {
                // The fixture entity doesn't carry this component — nothing to
                // assert for it here.
                continue;
            };
            covered += 1;

            // Fresh world + fresh entity: `from_json` must reconstruct the
            // component from the captured JSON alone.
            let mut dst = World::new();
            let target = spawn_anchor_target(&mut dst);
            (reg.from_json)(&mut dst, target, &json).unwrap_or_else(|e| {
                panic!("from_json failed for {}: {}", reg.type_name, e);
            });

            let restored = (reg.to_json)(&dst, target).unwrap_or_else(|| {
                panic!(
                    "{} missing after from_json — component was not added",
                    reg.type_name
                )
            });
            assert_eq!(
                restored, json,
                "{} JSON did not round-trip through from_json",
                reg.type_name
            );
        }

        // Sanity: the fixture must reach a meaningful slice of the registry,
        // otherwise a silent registration regression could make this test
        // pass vacuously.
        assert!(
            covered >= 6,
            "expected the fixture to cover at least 6 components, got {covered}"
        );
    }

    /// **A record round-trips every component the fixture carries.**
    ///
    /// `column_to_record` then `stage` on a fresh entity leaves the same JSON view.
    #[test]
    fn record_roundtrip_covers_every_present_component() {
        let mut src = World::new();
        let entity = spawn_representative_entity(&mut src);

        for reg in inventory::iter::<ComponentRegistration> {
            let before = (reg.to_json)(&src, entity);
            let mut dst = World::new();
            let target = spawn_anchor_target(&mut dst);
            let Some(copied) = copy_through_record(reg, &src, entity, &mut dst, target) else {
                continue;
            };
            copied.unwrap_or_else(|e| {
                panic!("the record round trip failed for {}: {}", reg.type_name, e);
            });

            let after = (reg.to_json)(&dst, target);
            assert!(
                after.is_some(),
                "{} missing after the record round trip",
                reg.type_name
            );
            assert_eq!(
                after, before,
                "{} did not round-trip through a record",
                reg.type_name
            );
        }
    }
}
