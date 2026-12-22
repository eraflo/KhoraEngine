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

//! Editor application root: `EditorApp`, the editor's `EngineApp` and `PhaseProvider`.
//!
//! Per-frame work lives in the focused modules (`input`, `commands`, `hot_reload`).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use khora_sdk::editor_ui::EditorRequest;
use khora_sdk::khora_core::renderer::api::resource::ViewInfo;
use khora_sdk::khora_core::ui::EditorOverlay;
use khora_sdk::prelude::ecs::*;
use khora_sdk::winit;
use khora_sdk::{EditorShell, EditorState, LogEntry};
use khora_sdk::{GameWorld, Runtime};

use crate::camera::EditorCamera;
use crate::commands::CommandHistory;

use crate::input::InputState;
use crate::ops;
use crate::ops::prefab_overrides::{inspect_against, revert_instance};
use crate::project_prefabs::ProjectPrefabs;
use crate::project_vfs::ProjectVfs;
use khora_sdk::khora_data::ecs::World;
use khora_sdk::khora_data::scene::{instance_of, prefab_world, InstanceOf};

mod engine_app;
mod layout;
pub(crate) mod project_open;
mod startup;
mod trust_view;

pub struct EditorApp {
    camera: Arc<Mutex<EditorCamera>>,
    editor_state: Arc<Mutex<EditorState>>,
    command_history: Arc<Mutex<CommandHistory>>,
    log_handle: Arc<Mutex<Vec<LogEntry>>>,
    shell: Option<Arc<Mutex<Box<dyn EditorShell>>>>,
    overlay: Option<Arc<Mutex<Box<dyn EditorOverlay>>>>,
    /// The winit window, kept from `setup` for the overlay's `begin_frame`
    /// and `handle_window_event`.
    raw_window: Option<Arc<winit::window::Window>>,
    /// The engine's monitors, read each frame into `EditorState::status`
    /// (CPU/GPU load, VRAM, draw calls, triangles).
    monitors: Option<khora_sdk::MonitorRegistry>,
    /// Live agent registry. The Control Plane workspace enumerates the agents
    /// from it.
    agent_registry: Option<Arc<Mutex<khora_sdk::AgentRegistry>>>,
    /// The DCC's context, read each frame for the Control Plane summary bar
    /// (mode, budget multiplier, hardware load).
    dcc_context: Option<Arc<std::sync::RwLock<khora_sdk::DccContext>>>,
    /// The DCC's last decision, for the Control Plane inspector.
    decision_watch: Option<khora_sdk::khora_core::agent::gorna::DecisionWatch>,
    /// The view info computed in `before_agents` for the frame.
    last_view_info: Option<ViewInfo>,
    input: InputState,
    /// Whether the wireframe debug overlay is on, toggled from the command palette.
    ///
    /// Pushed into the shared `WireframeConfig` each frame in `before_agents`.
    wireframe_enabled: bool,
    last_frame_time: Instant,
    /// The editor camera's view, which `RenderFlow` renders when the scene has
    /// no active `Camera` (Editing); updated each frame in `before_agents`.
    viewport_override: khora_sdk::khora_data::render::EditorViewportOverride,
    /// The open project's VFS, through which scene I/O, asset listing and hot
    /// reload go; `None` while no project is open.
    project_vfs: Option<Arc<Mutex<ProjectVfs>>>,
    /// The engine's watch over asset trees, which the project's VFS reads its
    /// changes from beside the script and shader pumps.
    asset_watch: Arc<khora_sdk::AssetWatch>,
    /// The engine's store of loaded assets, by uuid: where a viewport click
    /// reads the bounds of the mesh an entity references.
    asset_store: khora_sdk::khora_data::AssetStore,
    /// The assets root whose scripts are mounted: the open project's, once
    /// [`project_scripts::follow_open_project`](crate::project_scripts) caught up.
    mounted_scripts: Option<std::path::PathBuf>,
    /// The `--project` being opened behind the film, until its index lands.
    opening: Option<project_open::OpeningProject>,
    /// The startup's hold on the engine's `Readiness` while the project
    /// files what it opens with in steps.
    startup_hold: Option<khora_sdk::ReadinessHold>,
    /// What the user decided of each project, read when a project is first
    /// opened — never by an editor that opens none, a test's.
    trust_store: Option<Arc<khora_sdk::trust::TrustStore>>,
    /// The trust of the project open, as the engine shares it.
    project_trust_state: Option<Arc<khora_sdk::trust::ProjectTrustState>>,
    /// The run's refusals and project trust, which a file opened outside any
    /// project is read through.
    reads: crate::project_vfs::ProjectReads,
    /// The folder File > Open Project picked, opened once the frame can.
    picked_project: Option<std::path::PathBuf>,
    /// What is wrong with the project's scripts, as the engine finds it.
    problems: Option<Arc<khora_sdk::khora_core::problems::Problems>>,
    /// What the project's scripts declare, as the engine lists it — the
    /// names the panels keep a new script clear of.
    script_catalog: Option<Arc<khora_sdk::khora_core::script::ScriptCatalog>>,
    /// The inspected entity's instance and its prefab's values, kept while
    /// the selection and the project's files stay the same.
    prefab_view: Option<PrefabView>,
    /// The prefabs a game in play spawns from: the open project's.
    play_prefabs: Arc<crate::play_prefabs::PlayPrefabs>,
    /// The open project's prefabs, as a script's `Spawn` is checked against
    /// them — shared with the runtime.
    prefab_catalog: khora_sdk::khora_data::scene::PrefabCatalog,
    /// The asset service the engine resolves the scene's asset references through.
    ///
    /// The open project serves its assets through it (see
    /// [`ProjectVfs::share_assets`]); empty while no project is open.
    ///
    /// [`ProjectVfs::share_assets`]: crate::project_vfs::ProjectVfs::share_assets
    shared_assets: Arc<Mutex<khora_sdk::AssetService>>,
    /// The engine's scene loads: an opened scene and Stop's restore are
    /// filed there, prepared off the frame.
    scene_loads: Option<Arc<khora_sdk::SceneLoadHub>>,
    /// The loading screen over the shell while the editor starts; dropped
    /// once it has faded out.
    loading: Option<crate::panels::loading::LoadingHandle>,
    /// Whether the brand theme and typefaces are on the shell already.
    brand_installed: bool,
    /// What the editor last showed of the project's trust.
    trust_view: trust_view::TrustView,
}

impl EditorApp {
    fn cache_services(&mut self, runtime: &Runtime) {
        self.scene_loads = runtime
            .resources
            .get::<Arc<khora_sdk::SceneLoadHub>>()
            .cloned();
        if let Some(watch) = runtime
            .resources
            .get::<Arc<khora_sdk::AssetWatch>>()
            .cloned()
        {
            self.asset_watch = watch;
        }
        if let Some(store) = runtime
            .resources
            .get::<khora_sdk::khora_data::AssetStore>()
            .cloned()
        {
            self.asset_store = store;
        }
        self.problems = runtime
            .resources
            .get::<Arc<khora_sdk::khora_core::problems::Problems>>()
            .cloned();
        self.project_trust_state = runtime
            .resources
            .get::<Arc<khora_sdk::trust::ProjectTrustState>>()
            .cloned();
        self.reads = crate::project_vfs::ProjectReads::of(runtime);
        self.script_catalog = runtime
            .resources
            .get::<Arc<khora_sdk::khora_core::script::ScriptCatalog>>()
            .cloned();
        if let Some(camera) = runtime
            .resources
            .get::<std::sync::Arc<std::sync::Mutex<EditorCamera>>>()
            .cloned()
        {
            self.camera = camera;
        }
        self.overlay = runtime
            .backends
            .get::<Arc<Mutex<Box<dyn EditorOverlay>>>>()
            .cloned();
        self.monitors = runtime
            .resources
            .get::<khora_sdk::MonitorRegistry>()
            .cloned();
        self.agent_registry = runtime
            .resources
            .get::<Arc<Mutex<khora_sdk::AgentRegistry>>>()
            .cloned();
        self.dcc_context = runtime
            .resources
            .get::<Arc<std::sync::RwLock<khora_sdk::DccContext>>>()
            .cloned();
        self.decision_watch = runtime
            .resources
            .get::<khora_sdk::khora_core::agent::gorna::DecisionWatch>()
            .cloned();
        self.raw_window = runtime
            .resources
            .get::<Arc<winit::window::Window>>()
            .cloned();
    }

    fn tick_state(&mut self, world: &mut GameWorld) {
        let mut state = match self.editor_state.lock() {
            Ok(s) => s,
            Err(_) => return,
        };
        state.ctrl_held = self.input.ctrl_held;

        ops::process_spawns(world, &mut state);
        ops::process_reparents(world, &mut state);

        let deletes = state.take_requests(|request| match request {
            EditorRequest::DeleteEntity { entity } => Ok(entity),
            other => Err(other),
        });
        for entity in deletes {
            world.despawn(entity);
            state.selection.remove(&entity);
            if state.inspected.as_ref().is_some_and(|i| i.entity == entity) {
                state.inspected = None;
            }
            log::info!("Deleted entity {:?}", entity);
        }

        let duplicates = state.take_requests(|request| match request {
            EditorRequest::DuplicateEntity { entity } => Ok(entity),
            other => Err(other),
        });
        for entity in duplicates {
            // A duplicated prefab instance stays one: its prefab is read to
            // derive the copy's members from the copy's new root.
            match self.project_vfs.as_deref() {
                Some(pvfs) => ops::duplicate_entity(
                    world,
                    entity,
                    &mut state,
                    &crate::project_prefabs::ProjectPrefabs(pvfs),
                ),
                None => ops::duplicate_entity(
                    world,
                    entity,
                    &mut state,
                    &khora_sdk::khora_data::scene::NoPrefabs,
                ),
            }
        }

        let additions = state.take_requests(|request| match request {
            EditorRequest::AddComponent { entity, type_name } => Ok((entity, type_name)),
            other => Err(other),
        });
        for (entity, type_name) in additions {
            ops::add_component_to_entity(world, entity, &type_name);
        }

        let reverts = state.take_requests(|request| match request {
            EditorRequest::RevertPrefab { entity } => Ok(entity),
            other => Err(other),
        });
        for entity in reverts {
            revert_prefab_instance(self.project_vfs.as_deref(), world, entity, &mut state);
        }

        ops::extract_scene_tree(world, &mut state);
        ops::extract_inspected(world, &mut state);
        attach_prefab_view(
            &mut self.prefab_view,
            self.project_vfs.as_deref(),
            world,
            &mut state,
        );

        if let Ok(log_entries) = self.log_handle.lock() {
            state.log_entries.clone_from(&log_entries);
        }
        if let Some(problems) = &self.problems {
            let loads = state.take_requests(|request| match request {
                EditorRequest::ReportLoadProblems { problems } => Ok(problems),
                other => Err(other),
            });
            for load in loads {
                problems.report(khora_sdk::khora_core::problems::ProblemSource::Load, load);
            }
            let saves = state.take_requests(|request| match request {
                EditorRequest::ReportSaveProblems { problems } => Ok(problems),
                other => Err(other),
            });
            for save in saves {
                problems.report(khora_sdk::khora_core::problems::ProblemSource::Save, save);
            }
            let generation = problems.generation();
            if generation != state.problems_generation {
                state.problems = problems.all();
                state.data_problems =
                    problems.of_source(&khora_sdk::khora_core::problems::ProblemSource::Data);
                state.problems_generation = generation;
            }
        }
        if let Some(catalog) = &self.script_catalog {
            crate::project_scripts::mirror_declared_names(catalog, &mut state);
        }

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32();
        self.last_frame_time = now;
        state.status.frame_time_ms = dt * 1000.0;
        state.status.fps = if dt > 0.0 { 1.0 / dt } else { 0.0 };
        state.status.entity_count = state.entity_count;

        // Live telemetry into the status. Only the fields
        // actually reported are updated; missing reports leave the
        // previous value untouched (status fields default to 0).
        if let Some(ref monitors) = self.monitors {
            use khora_sdk::MonitoredResourceType;
            for monitor in monitors.get_all_monitors() {
                match monitor.resource_type() {
                    MonitoredResourceType::Vram => {
                        let r = monitor.get_usage_report();
                        state.status.vram_mb = r.current_bytes as f32 / (1024.0 * 1024.0);
                    }
                    MonitoredResourceType::Hardware => {
                        if let Some(hw) = monitor.get_hardware_report() {
                            state.status.cpu_load = hw.cpu_load;
                            if let Some(g) = hw.gpu_load {
                                state.status.gpu_load = Some(g);
                            }
                        }
                    }
                    MonitoredResourceType::SystemRam => {
                        let r = monitor.get_usage_report();
                        state.status.memory_used_mb = r.current_bytes as f32 / (1024.0 * 1024.0);
                    }
                }
            }
        }
        // The machine's loads, as the DCC read them on its own thread.
        if let Some(context) = &self.dcc_context {
            if let Ok(context) = context.read() {
                state.status.cpu_load = context.hardware.cpu_load;
                state.status.frame_target_ms = context.setpoint.as_secs_f32() * 1_000.0;
                // The DCC is the authority: an unknown load reads unknown.
                state.status.gpu_load = context.hardware.gpu_load;
            }
        }

        let status_copy = state.status.clone();
        drop(state);

        if let Some(ref shell) = self.shell {
            if let Ok(mut shell) = shell.lock() {
                shell.set_status(status_copy);
            }
        }
    }
}

impl khora_sdk::PhaseProvider for EditorApp {
    fn custom_phases(&self) -> Vec<khora_sdk::ExecutionPhase> {
        Vec::new()
    }

    fn removed_phases(&self) -> Vec<khora_sdk::ExecutionPhase> {
        Vec::new()
    }
}

/// What decides which instance an entity belongs to.
///
/// The entity, the project files' generation, and its ancestors with the
/// prefab each links to: a reparent, an unlink or a prefab rewritten changes it.
#[derive(Clone, PartialEq)]
struct ViewKey {
    entity: EntityId,
    generation: u64,
    ancestry: Vec<(EntityId, Option<khora_sdk::khora_core::asset::AssetUUID>)>,
}

/// Returns `entity` and its ancestors, each with the prefab it links to.
fn ancestry(
    world: &GameWorld,
    entity: EntityId,
) -> Vec<(EntityId, Option<khora_sdk::khora_core::asset::AssetUUID>)> {
    let inner = world.inner_world();
    let mut chain = Vec::new();
    let mut current = Some(entity);
    while let Some(at) = current {
        if chain.iter().any(|(seen, _)| *seen == at) {
            break;
        }
        let link = inner
            .get::<khora_sdk::khora_data::ecs::PrefabInstance>(at)
            .map(|link| link.prefab);
        chain.push((at, link));
        current = inner
            .get::<khora_sdk::khora_data::ecs::Parent>(at)
            .map(|parent| parent.0)
            .filter(|parent| inner.contains(*parent));
    }
    chain
}

/// The inspected entity's instance and its prefab expanded under the instance root.
///
/// Valid for one selection under one generation of the project's files.
struct PrefabView {
    key: ViewKey,
    found: Option<(InstanceOf, World)>,
    path: Option<String>,
    /// Whether the prefab is a part of an imported file, which takes no
    /// changes.
    read_only: bool,
}

/// Sees the inspected entity against its instance's prefab, if it belongs to one.
///
/// The prefab is read once per selection and project generation; the
/// comparison runs every frame, so an edit shows its override at once.
fn attach_prefab_view(
    view: &mut Option<PrefabView>,
    project_vfs: Option<&Mutex<ProjectVfs>>,
    world: &GameWorld,
    state: &mut EditorState,
) {
    let Some(inspected) = state.inspected.as_mut() else {
        *view = None;
        return;
    };
    let Some(pvfs) = project_vfs else {
        return;
    };
    let generation = pvfs.lock().map(|vfs| vfs.generation()).unwrap_or(0);
    let key = ViewKey {
        entity: inspected.entity,
        generation,
        ancestry: ancestry(world, inspected.entity),
    };
    if view.as_ref().map(|view| &view.key) != Some(&key) {
        let prefabs = ProjectPrefabs(pvfs);
        let inner = world.inner_world();
        let found = instance_of(inner, inspected.entity, &prefabs).and_then(|instance| {
            prefab_world(inner, &instance, &prefabs)
                .ok()
                .map(|scratch| (instance, scratch))
        });
        let (path, read_only) = found
            .as_ref()
            .and_then(|(instance, _)| {
                let vfs = pvfs.lock().ok()?;
                Some((
                    vfs.rel_path_of(instance.prefab),
                    vfs.is_part_of_a_file(instance.prefab),
                ))
            })
            .unwrap_or((None, false));
        *view = Some(PrefabView {
            key,
            found,
            path,
            read_only,
        });
    }
    let Some(PrefabView {
        found: Some((instance, scratch)),
        path,
        read_only,
        ..
    }) = view.as_ref()
    else {
        return;
    };
    inspected.prefab = inspect_against(world.inner_world(), inspected.entity, instance, scratch)
        .map(|mut prefab| {
            prefab.prefab_path = path.clone();
            prefab.read_only = *read_only;
            prefab
        });
}

/// Takes the instance `entity` belongs to back to its prefab's values.
fn revert_prefab_instance(
    project_vfs: Option<&Mutex<ProjectVfs>>,
    world: &GameWorld,
    entity: EntityId,
    state: &mut EditorState,
) {
    let Some(pvfs) = project_vfs else {
        return;
    };
    let prefabs = ProjectPrefabs(pvfs);
    let inner = world.inner_world();
    let Some(instance) = instance_of(inner, entity, &prefabs) else {
        return;
    };
    match prefab_world(inner, &instance, &prefabs) {
        Ok(scratch) => {
            for edit in revert_instance(inner, &instance, &scratch) {
                state.push_edit(edit);
            }
        }
        Err(e) => log::error!("Failed to read the prefab to revert to: {e}"),
    }
}

#[cfg(test)]
mod tests;
