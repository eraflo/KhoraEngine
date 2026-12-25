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

//! Runs every registered check on the world and reports what they find.
//!
//! The checks are the components' own (`#[component(check = …)]`) and those
//! over entities ([`EntityCheckRegistration`]); what they find goes to
//! [`Problems`] as [`ProblemSource::Data`].
//!
//! One problem per field, located by entity, component and field; an entity
//! check's is located by entity and component, with no field. Each report
//! replaces the last, so a fixed value's problem leaves. A problem is logged
//! when it appears and when it leaves, never every frame. No value is rewritten.
//!
//! [`Problems`]: khora_core::problems::Problems
//! [`ProblemSource::Data`]: khora_core::problems::ProblemSource::Data

use std::collections::HashSet;
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::problems::{Problem, ProblemSource, Problems};
use khora_core::Runtime;

use crate::ecs::{
    DataSystemRegistration, EntityCheckRegistration, SystemContext, TickPhase, World,
};
use crate::scene::ComponentRegistration;

/// Reports what every registered check finds on `world` to the runtime's
/// `Arc<Problems>`; does nothing on a runtime without one.
pub(crate) fn component_checks(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    let Some(problems) = runtime.resources.get::<Arc<Problems>>() else {
        return;
    };
    let mut found = Vec::new();
    for registration in inventory::iter::<ComponentRegistration> {
        let Some(check) = registration.check else {
            continue;
        };
        for (entity, problem) in check(world) {
            found.push(Problem {
                entity: Some(entity),
                component: Some(registration.type_name.to_owned()),
                field: Some(problem.field.to_owned()),
                ..Problem::new(problem.severity, problem.message)
            });
        }
    }
    for registration in inventory::iter::<EntityCheckRegistration> {
        for problem in (registration.check)(world) {
            found.push(Problem {
                entity: Some(problem.entity),
                component: Some(problem.component.to_owned()),
                ..Problem::new(problem.severity, problem.message)
            });
        }
    }
    // One order whatever the world's layout, so an unchanged world reports
    // the same list and changes nothing.
    found.sort_by(|a, b| {
        (
            &a.component,
            a.entity.map(|e| (e.index, e.generation)),
            &a.field,
            &a.message,
        )
            .cmp(&(
                &b.component,
                b.entity.map(|e| (e.index, e.generation)),
                &b.field,
                &b.message,
            ))
    });

    let before = problems.of_source(&ProblemSource::Data);
    if before == found {
        return;
    }
    // Logged when a problem appears and when it goes.
    let listed: HashSet<_> = before.iter().map(identity).collect();
    let lasting: HashSet<_> = found.iter().map(identity).collect();
    for problem in found.iter().filter(|p| !listed.contains(&identity(p))) {
        log::warn!("{}", describe(problem));
    }
    for problem in before.iter().filter(|p| !lasting.contains(&identity(p))) {
        log::info!("fixed: {}", describe(problem));
    }
    problems.report(ProblemSource::Data, found);
}

/// Returns what tells `problem` from the others: its component, its entity, and its field.
///
/// A field going from one unusable number to another keeps its problem. One
/// with no field is told by its message, the only thing two entity checks'
/// problems under one component differ by.
fn identity(problem: &Problem) -> (Option<&str>, Option<EntityId>, Option<&str>, Option<&str>) {
    let field = problem.field.as_deref();
    let message = field.is_none().then_some(problem.message.as_str());
    (problem.component.as_deref(), problem.entity, field, message)
}

/// Describes `problem` in words, as
/// `Camera.z_near on entity 3v0: near must be greater than 0 (it is 0)`.
///
/// One with no field names its component alone.
fn describe(problem: &Problem) -> String {
    let component = problem.component.as_deref().unwrap_or("?");
    let place = match &problem.field {
        Some(field) => format!("{component}.{field}"),
        None => component.to_owned(),
    };
    format!(
        "{place} on entity {}: {}",
        problem.entity.map_or_else(
            || "?".to_owned(),
            |e| format!("{}v{}", e.index, e.generation)
        ),
        problem.message
    )
}

inventory::submit! {
    DataSystemRegistration {
        name: "component_checks",
        phase: TickPhase::Maintenance,
        run: component_checks,
        order_hint: 30,
        // After the frame's script writes land: what it checks is the
        // frame's last word.
        runs_after: &["script_commands"],
        observes: &[],
        role: crate::ecs::Role::Upkeep,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use khora_core::ecs::entity::EntityId;
    use khora_core::problems::{Problem, ProblemSeverity, ProblemSource, Problems};

    use super::*;
    use crate::ecs::Camera;

    /// A runtime holding a fresh `Arc<Problems>`, and that `Problems`.
    fn wired() -> (Runtime, Arc<Problems>) {
        let problems = Arc::new(Problems::default());
        let mut runtime = Runtime::default();
        runtime.resources.insert(problems.clone());
        (runtime, problems)
    }

    fn run(world: &mut World, runtime: &Runtime) {
        component_checks(
            world,
            runtime,
            &mut OutputDeck::new(),
            crate::ecs::SystemContext {
                since: crate::ecs::Tick(0),
                resumed: false,
                scope: None,
            },
        );
    }

    /// The problems found in the scene's data: no module, a component.
    fn data_problems(problems: &Problems) -> Vec<Problem> {
        problems
            .all()
            .into_iter()
            .filter(|problem| problem.module.is_none() && problem.component.is_some())
            .collect()
    }

    /// A camera whose near plane sits at its eye.
    fn broken_camera() -> Camera {
        Camera::new_perspective(1.0, 0.0, 100.0)
    }

    /// A problem the running instances reported.
    fn running_problem() -> Problem {
        Problem {
            behavior: Some("Guard".to_owned()),
            ..Problem::of_file(ProblemSeverity::Error, "guard.erg", 3, 5, "faulted")
        }
    }

    /// A world with a usable camera and one whose near plane is 0: one
    /// `Data` problem, an error on that camera's `z_near`, naming the value.
    #[test]
    fn component_checks_reports_a_broken_camera_with_its_entity() {
        let (runtime, problems) = wired();
        let mut world = World::new();
        world.spawn(Camera::default_perspective());
        let broken = world.spawn(broken_camera());

        run(&mut world, &runtime);

        let found = data_problems(&problems);
        assert_eq!(found.len(), 1, "{found:?}");
        let problem = &found[0];
        assert_eq!(problem.severity, ProblemSeverity::Error);
        assert_eq!(problem.entity, Some(broken));
        assert_eq!(problem.component.as_deref(), Some("Camera"));
        assert_eq!(problem.field.as_deref(), Some("z_near"));
        assert!(problem.message.contains('0'), "{}", problem.message);
        assert_eq!(
            world.get::<Camera>(broken),
            Some(&broken_camera()),
            "the value is kept"
        );
    }

    /// The near plane moved to 0.1: the next run holds no `Data` problem.
    #[test]
    fn component_checks_clears_the_problem_once_fixed() {
        let (runtime, problems) = wired();
        let mut world = World::new();
        let camera = world.spawn(broken_camera());
        run(&mut world, &runtime);
        assert_eq!(data_problems(&problems).len(), 1, "the premise");

        world.get_mut::<Camera>(camera).expect("the camera").z_near = 0.1;
        run(&mut world, &runtime);

        assert!(problems.all().is_empty(), "{:?}", problems.all());
    }

    /// A despawned broken camera takes its problem with it.
    #[test]
    fn component_checks_forgets_a_despawned_camera() {
        let (runtime, problems) = wired();
        let mut world = World::new();
        let camera = world.spawn(broken_camera());
        run(&mut world, &runtime);
        assert_eq!(data_problems(&problems).len(), 1, "the premise");

        world.despawn(camera);
        run(&mut world, &runtime);

        assert!(problems.all().is_empty(), "{:?}", problems.all());
    }

    /// What another source reported stays, whether the checks find a problem
    /// or clear theirs.
    #[test]
    fn component_checks_leaves_other_sources_alone() {
        let (runtime, problems) = wired();
        problems.report(ProblemSource::Running, vec![running_problem()]);
        let mut world = World::new();
        let camera = world.spawn(broken_camera());

        run(&mut world, &runtime);
        let all = problems.all();
        assert!(all.contains(&running_problem()), "{all:?}");
        assert_eq!(all.len(), 2, "{all:?}");

        world.get_mut::<Camera>(camera).expect("the camera").z_near = 0.1;
        run(&mut world, &runtime);
        assert_eq!(problems.all(), vec![running_problem()]);
    }

    /// The same world checked again reports the same list: nothing changes,
    /// and the generation a tool polls stays put.
    #[test]
    fn component_checks_on_an_unchanged_world_changes_nothing() {
        let (runtime, problems) = wired();
        let mut world = World::new();
        world.spawn(broken_camera());
        run(&mut world, &runtime);
        let generation = problems.generation();
        assert_ne!(generation, 0, "the premise: a first report");

        run(&mut world, &runtime);
        run(&mut world, &runtime);

        assert_eq!(problems.generation(), generation);
        assert_eq!(data_problems(&problems).len(), 1);
    }

    /// A clean world reports nothing.
    #[test]
    fn component_checks_of_a_clean_world_reports_nothing() {
        let (runtime, problems) = wired();
        let mut world = World::new();
        world.spawn(Camera::default_perspective());
        world.spawn(Camera::default_orthographic());

        run(&mut world, &runtime);

        assert!(problems.all().is_empty(), "{:?}", problems.all());
        assert_eq!(problems.generation(), 0);
    }

    /// No `Arc<Problems>` in the runtime: the checks have nowhere to report,
    /// and the system returns without panicking, the world untouched.
    #[test]
    fn a_world_without_problems_resource_is_fine() {
        let runtime = Runtime::default();
        let mut world = World::new();
        let camera = world.spawn(broken_camera());

        run(&mut world, &runtime);

        assert_eq!(world.get::<Camera>(camera), Some(&broken_camera()));
    }

    /// The checks are a `Maintenance` data system that runs after the script
    /// commands land, so what a script wrote this frame is what is checked.
    #[test]
    fn component_checks_run_at_maintenance_after_the_script_commands() {
        let system = inventory::iter::<crate::ecs::DataSystemRegistration>
            .into_iter()
            .find(|system| system.name == "component_checks")
            .expect("a `component_checks` data system is registered");

        assert_eq!(system.phase, crate::ecs::TickPhase::Maintenance);
        assert!(
            system.runs_after.contains(&"script_commands"),
            "runs after the script commands: {:?}",
            system.runs_after
        );
    }

    /// Two broken cameras: each problem carries its own entity.
    #[test]
    fn component_checks_locates_each_problem_on_its_own_entity() {
        let (runtime, problems) = wired();
        let mut world = World::new();
        let first = world.spawn(broken_camera());
        let second = world.spawn(broken_camera());

        run(&mut world, &runtime);

        let mut entities: Vec<EntityId> = data_problems(&problems)
            .into_iter()
            .filter_map(|problem| problem.entity)
            .collect();
        entities.sort_by_key(|e| (e.index, e.generation));
        let mut expected = vec![first, second];
        expected.sort_by_key(|e| (e.index, e.generation));
        assert_eq!(entities, expected);
    }

    /// A light checks itself too: a spot light whose range is 0 is one
    /// `Data` error on that light's `light_type.Spot.range`, its value kept.
    #[test]
    fn a_light_problem_reaches_the_problems_list() {
        use crate::ecs::Light;
        use khora_core::renderer::light::{LightType, SpotLight};

        let (runtime, problems) = wired();
        let mut world = World::new();
        world.spawn(Light::spot());
        let unlit = Light::new(LightType::Spot(SpotLight {
            range: 0.0,
            ..SpotLight::default()
        }));
        let broken = world.spawn(unlit.clone());

        run(&mut world, &runtime);

        let found = problems.of_source(&ProblemSource::Data);
        assert_eq!(found.len(), 1, "{found:?}");
        let problem = &found[0];
        assert_eq!(problem.severity, ProblemSeverity::Error);
        assert_eq!(problem.entity, Some(broken));
        assert_eq!(problem.component.as_deref(), Some("Light"));
        assert_eq!(problem.field.as_deref(), Some("light_type.Spot.range"));
        assert_eq!(
            world.get::<Light>(broken).map(|light| light.light_type),
            Some(unlit.light_type),
            "the value is kept"
        );
    }

    /// **A disabled light is still checked**: enabling a spot whose range is 0
    /// would not light, so it is one `Data` problem on its range.
    #[test]
    fn a_disabled_broken_light_is_still_reported() {
        use crate::ecs::Light;
        use khora_core::renderer::light::{LightType, SpotLight};

        let (runtime, problems) = wired();
        let mut world = World::new();
        let mut unlit = Light::new(LightType::Spot(SpotLight {
            range: 0.0,
            ..SpotLight::default()
        }));
        unlit.enabled = false;
        let broken = world.spawn(unlit);

        run(&mut world, &runtime);

        let found = problems.of_source(&ProblemSource::Data);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].severity, ProblemSeverity::Error);
        assert_eq!(found[0].entity, Some(broken));
        assert_eq!(found[0].component.as_deref(), Some("Light"));
        assert_eq!(found[0].field.as_deref(), Some("light_type.Spot.range"));
    }

    /// **What an entity lacks and what a value holds are reported together.**
    ///
    /// A camera whose near plane is 0 and a mesh with no material are both
    /// `Data` problems; each fixed leaves the other.
    #[test]
    fn an_entity_check_and_a_component_check_report_together() {
        use crate::ecs::AssetRef;
        use khora_core::asset::{AssetUUID, Material};
        use khora_core::renderer::api::gpu_scene::Mesh;

        let (runtime, problems) = wired();
        let mut world = World::new();
        let camera = world.spawn(broken_camera());
        let bare_mesh = world.spawn(AssetRef::<Mesh>::Asset(AssetUUID::new_v5("crate.obj")));
        let reported = || -> Vec<(Option<EntityId>, Option<String>)> {
            let mut places: Vec<_> = problems
                .of_source(&ProblemSource::Data)
                .into_iter()
                .map(|problem| (problem.entity, problem.component))
                .collect();
            places.sort_by(|a, b| a.1.cmp(&b.1));
            places
        };
        let on_the_mesh = (Some(bare_mesh), Some("AssetRef<Mesh>".to_owned()));
        let on_the_camera = (Some(camera), Some("Camera".to_owned()));

        run(&mut world, &runtime);
        assert_eq!(reported(), vec![on_the_mesh.clone(), on_the_camera]);

        world.get_mut::<Camera>(camera).expect("the camera").z_near = 0.1;
        run(&mut world, &runtime);
        assert_eq!(reported(), vec![on_the_mesh], "the camera is fixed");

        world.get_mut::<Camera>(camera).expect("the camera").z_near = 0.0;
        world
            .add_component(
                bare_mesh,
                AssetRef::<Box<dyn Material>>::Asset(AssetUUID::new_v5("wood.kmat")),
            )
            .expect("the mesh takes a material");
        run(&mut world, &runtime);
        assert_eq!(
            reported(),
            vec![(Some(camera), Some("Camera".to_owned()))],
            "the mesh is fixed"
        );
    }

    /// A problem of a whole component is told without a field; one of a field
    /// names it.
    #[test]
    fn a_problem_with_no_field_is_told_by_its_component_alone() {
        let of_the_mesh = Problem {
            entity: Some(EntityId {
                index: 3,
                generation: 0,
            }),
            component: Some("AssetRef<Mesh>".to_owned()),
            ..Problem::new(ProblemSeverity::Warning, "the mesh has no material")
        };
        assert_eq!(
            describe(&of_the_mesh),
            "AssetRef<Mesh> on entity 3v0: the mesh has no material"
        );

        let of_a_field = Problem {
            component: Some("Camera".to_owned()),
            field: Some("z_near".to_owned()),
            ..of_the_mesh
        };
        assert_eq!(
            describe(&of_a_field),
            "Camera.z_near on entity 3v0: the mesh has no material"
        );
    }

    /// The name of the entities the tests' own two entity checks are about.
    const WATCHED_BY_TWO: &str = "watched by two entity checks";

    /// Reports each entity named [`WATCHED_BY_TWO`] as the entity check `finding` would.
    fn on_the_watched(world: &World, finding: &str) -> Vec<crate::ecs::EntityProblem> {
        world
            .query::<(EntityId, &crate::ecs::Name)>()
            .filter(|(_, name)| name.0 == WATCHED_BY_TWO)
            .map(|(entity, _)| crate::ecs::EntityProblem {
                entity,
                component: "Name",
                severity: ProblemSeverity::Warning,
                message: finding.to_owned(),
            })
            .collect()
    }

    inventory::submit! {
        EntityCheckRegistration {
            name: "tests_every_watched_entity",
            check: |world| on_the_watched(world, "it is watched"),
        }
    }

    inventory::submit! {
        EntityCheckRegistration {
            name: "tests_a_watched_entity_with_a_camera",
            check: |world| {
                let mut found = on_the_watched(world, "it holds a camera");
                found.retain(|problem| world.get::<Camera>(problem.entity).is_some());
                found
            },
        }
    }

    /// **Two entity checks' problems under one component are logged apart.**
    ///
    /// Neither has a field to tell them by. The second appears while the first
    /// lasts, and is logged as the first was: once, when it appears.
    #[test]
    fn a_second_entity_checks_problem_on_the_same_component_is_logged() {
        use crate::ecs::Name;
        use crate::tests::logs::{record_warnings, warnings};

        let (runtime, problems) = wired();
        let mut world = World::new();
        let entity = world.spawn(Name::new(WATCHED_BY_TWO));
        record_warnings();

        run(&mut world, &runtime);
        let on = format!("Name on entity {}v{}", entity.index, entity.generation);
        assert_eq!(warnings(), vec![format!("{on}: it is watched")]);

        world
            .add_component(entity, Camera::default_perspective())
            .expect("the entity takes a camera");
        run(&mut world, &runtime);
        run(&mut world, &runtime);

        assert_eq!(
            problems.of_source(&ProblemSource::Data).len(),
            2,
            "both are listed"
        );
        assert_eq!(
            warnings(),
            vec![
                format!("{on}: it is watched"),
                format!("{on}: it holds a camera"),
            ]
        );
    }

    /// **One problem fixed among thousands costs a frame no more than reporting them.**
    ///
    /// A scene of meshes still waiting for their materials holds one problem
    /// each, and a frame giving one its material goes on. The cost is told
    /// against a frame changing nothing on the same world, whatever the machine.
    #[test]
    fn a_problem_fixed_among_thousands_is_reported_in_about_the_time_of_an_unchanged_frame() {
        use crate::ecs::AssetRef;
        use khora_core::asset::{AssetUUID, Material};
        use khora_core::renderer::api::gpu_scene::Mesh;
        use std::time::{Duration, Instant};

        /// The meshes with no material.
        const MESHES: usize = 4_000;
        /// How many unchanged frames the changed one may cost.
        const FRAMES_ALLOWED: u32 = 60;

        let (runtime, problems) = wired();
        let mut world = World::new();
        let mesh = AssetRef::<Mesh>::Asset(AssetUUID::new_v5("crate.obj"));
        let entities: Vec<EntityId> = (0..MESHES).map(|_| world.spawn(mesh.clone())).collect();
        run(&mut world, &runtime);
        let timed = |world: &mut World| -> Duration {
            let start = Instant::now();
            run(world, &runtime);
            start.elapsed()
        };
        // The slowest of a few: a frame the machine happened to stretch.
        let unchanged = (0..5)
            .map(|_| timed(&mut world))
            .max()
            .expect("five frames");

        world
            .add_component(
                entities[0],
                AssetRef::<Box<dyn Material>>::Asset(AssetUUID::new_v5("wood.kmat")),
            )
            .expect("the mesh takes a material");
        let changed = timed(&mut world);

        assert_eq!(
            problems.of_source(&ProblemSource::Data).len(),
            MESHES - 1,
            "the premise: one is fixed"
        );
        assert!(
            changed <= unchanged * FRAMES_ALLOWED,
            "one of {MESHES} problems fixed took {changed:?}, a frame changing nothing \
             {unchanged:?}"
        );
    }
}
