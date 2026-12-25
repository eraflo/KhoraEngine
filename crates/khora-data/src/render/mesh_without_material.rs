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

//! The check of the meshes with no material, which lit rendering does not draw.

use khora_core::asset::Material;
use khora_core::ecs::entity::EntityId;
use khora_core::problems::ProblemSeverity;
use khora_core::renderer::api::gpu_scene::Mesh;

use crate::ecs::{AssetRef, EntityCheckRegistration, EntityProblem, Without, World};

/// Returns a warning for each entity of `world` naming a mesh and no material.
fn mesh_without_material(world: &World) -> Vec<EntityProblem> {
    world
        .query::<(
            EntityId,
            &AssetRef<Mesh>,
            Without<AssetRef<Box<dyn Material>>>,
        )>()
        .map(|(entity, _, _)| EntityProblem {
            entity,
            component: "AssetRef<Mesh>",
            severity: ProblemSeverity::Warning,
            message: "the mesh has no material: lit rendering does not draw it".to_owned(),
        })
        .collect()
}

inventory::submit! {
    EntityCheckRegistration {
        name: "mesh_without_material",
        check: mesh_without_material,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use khora_core::asset::{
        AssetUUID, InlineMaterial, Material, ProceduralMesh, StandardMaterial,
    };
    use khora_core::ecs::entity::EntityId;
    use khora_core::lane::OutputDeck;
    use khora_core::problems::{Problem, ProblemSeverity, ProblemSource, Problems};
    use khora_core::renderer::api::gpu_scene::Mesh;
    use khora_core::Runtime;

    use crate::ecs::systems::component_checks::component_checks;
    use crate::ecs::{AssetRef, SystemContext, Tick, Transform, World};

    /// A world checked frame after frame, with the problems reported on it.
    struct Checked {
        world: World,
        runtime: Runtime,
        problems: Arc<Problems>,
    }

    impl Checked {
        fn new() -> Self {
            let problems = Arc::new(Problems::default());
            let mut runtime = Runtime::default();
            runtime.resources.insert(Arc::clone(&problems));
            Self {
                world: World::new(),
                runtime,
                problems,
            }
        }

        /// Runs the checks once, as a frame does; returns what they report.
        fn run(&mut self) -> Vec<Problem> {
            component_checks(
                &mut self.world,
                &self.runtime,
                &mut OutputDeck::new(),
                SystemContext {
                    since: Tick(0),
                    resumed: false,
                    scope: None,
                },
            );
            self.problems.of_source(&ProblemSource::Data)
        }
    }

    fn mesh() -> AssetRef<Mesh> {
        AssetRef::Asset(AssetUUID::new_v5("meshes/crate.obj"))
    }

    fn material() -> AssetRef<Box<dyn Material>> {
        AssetRef::Asset(AssetUUID::new_v5("materials/wood.kmat"))
    }

    /// The problem of `entity`, whose mesh has no material.
    fn no_material(entity: EntityId) -> Problem {
        Problem {
            entity: Some(entity),
            component: Some("AssetRef<Mesh>".to_owned()),
            field: None,
            ..Problem::new(
                ProblemSeverity::Warning,
                "the mesh has no material: lit rendering does not draw it",
            )
        }
    }

    /// **A mesh with no material is one problem while it lasts.**
    ///
    /// One warning on its entity, under its whole mesh reference. A second run
    /// reports the same, so the generation a tool polls moves once.
    #[test]
    fn a_mesh_without_material_is_one_problem_while_it_lasts() {
        let mut checked = Checked::new();
        let entity = checked.world.spawn((Transform::identity(), mesh()));
        let at_start = checked.problems.generation();

        assert_eq!(checked.run(), vec![no_material(entity)]);
        let reported = checked.problems.generation();
        assert_ne!(reported, at_start, "the first run reports it");

        assert_eq!(checked.run(), vec![no_material(entity)]);
        assert_eq!(
            checked.problems.generation(),
            reported,
            "the same problem is not reported again"
        );
    }

    /// Whatever form the mesh's reference takes, its entity needs a material,
    /// and each entity has its own problem.
    #[test]
    fn each_mesh_without_material_is_reported_whatever_names_it() {
        let mut checked = Checked::new();
        let of_the_project = checked.world.spawn(mesh());
        let procedural = checked
            .world
            .spawn(AssetRef::<Mesh>::Local(ProceduralMesh::unit_cube()));
        let made_in_code = checked
            .world
            .spawn(AssetRef::<Mesh>::Made(AssetUUID::new_v5("made")));

        let mut found = checked.run();
        found.sort_by_key(|problem| problem.entity.map(|e| (e.index, e.generation)));
        let mut expected = vec![of_the_project, procedural, made_in_code];
        expected.sort_by_key(|entity| (entity.index, entity.generation));
        let expected: Vec<Problem> = expected.into_iter().map(no_material).collect();
        assert_eq!(found, expected);
    }

    /// The mesh given a material: its problem leaves, and the other entity's
    /// stays.
    #[test]
    fn giving_it_a_material_clears_the_problem() {
        let mut checked = Checked::new();
        let given = checked.world.spawn((Transform::identity(), mesh()));
        let left = checked.world.spawn((Transform::identity(), mesh()));
        assert_eq!(checked.run().len(), 2, "the premise: neither has one");

        checked
            .world
            .add_component(given, material())
            .expect("the entity takes a material");

        assert_eq!(checked.run(), vec![no_material(left)]);
        checked
            .world
            .add_component(
                left,
                AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(
                    StandardMaterial::default(),
                ))),
            )
            .expect("the entity takes a material");
        assert_eq!(checked.run(), Vec::new(), "an inline material is one too");
    }

    /// A despawned mesh takes its problem with it.
    #[test]
    fn a_despawned_mesh_takes_its_problem_with_it() {
        let mut checked = Checked::new();
        let entity = checked.world.spawn((Transform::identity(), mesh()));
        assert_eq!(checked.run(), vec![no_material(entity)], "the premise");

        assert!(checked.world.despawn(entity));

        assert_eq!(checked.run(), Vec::new());
    }

    /// A mesh with a material has no problem; its material removed, it has one.
    #[test]
    fn removing_the_material_brings_the_problem() {
        let mut checked = Checked::new();
        let entity = checked
            .world
            .spawn((Transform::identity(), mesh(), material()));
        assert_eq!(checked.run(), Vec::new(), "it has its material");

        checked
            .world
            .remove_component::<AssetRef<Box<dyn Material>>>(entity)
            .expect("the entity gives its material up");

        assert_eq!(checked.run(), vec![no_material(entity)]);
    }

    /// Only a mesh needs a material: a material on its own and an entity
    /// holding neither have no problem, beside a mesh that has one.
    #[test]
    fn a_material_without_a_mesh_and_an_entity_with_neither_report_nothing() {
        let mut checked = Checked::new();
        checked.world.spawn((Transform::identity(), material()));
        checked.world.spawn(Transform::identity());
        let bare_mesh = checked.world.spawn((Transform::identity(), mesh()));

        assert_eq!(checked.run(), vec![no_material(bare_mesh)]);
    }
}
