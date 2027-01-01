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

//! **What a restricted project does not run is listed in the problems.** A
//! shader overlay a restricted project saves is ignored — the shader pump
//! hands it to no pipeline system — and the problems say so under
//! `ProblemSource::Restricted`: a warning, `Shader overlay ignored`, naming
//! the file and what to do.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use khora_core::lane::OutputDeck;
use khora_core::problems::{ProblemSeverity, ProblemSource, Problems};
use khora_core::renderer::traits::{GraphicsDevice, PipelineSystem};
use khora_core::Runtime;
use khora_data::ecs::{DataSystemRegistration, World};
use khora_io::asset::AssetWatch;
use khora_io::trust::{ProjectTrust, ProjectTrustState};
use khora_testkit::{FakeGpu, FakePipelines};

/// How long a save may take to reach the pump.
const MAX_WAIT: Duration = Duration::from_secs(10);

/// Runs the shader pump over `runtime` until `done` holds, or the wait ran
/// out. The watch reports from the OS's own thread.
fn run_until(runtime: &Runtime, mut done: impl FnMut() -> bool) {
    let system = inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == "shader_hot_reload")
        .expect("`shader_hot_reload` is registered");
    let mut world = World::new();
    let deadline = Instant::now() + MAX_WAIT;
    while !done() && Instant::now() < deadline {
        (system.run)(
            &mut world,
            runtime,
            &mut OutputDeck::new(),
            khora_data::ecs::SystemContext {
                since: khora_data::ecs::Tick(0),
                resumed: false,
                scope: None,
            },
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A project's assets, holding `shaders/lighting.wgsl`, watched by a runtime
/// whose project is open at `trust`, with the engine's problems, a recording
/// pipeline system and a device. Returns the runtime, the problems, the
/// pipelines and the shader file; the folder goes with the `TempDir`.
fn project_at(
    trust: ProjectTrust,
) -> (
    Runtime,
    Arc<Problems>,
    Arc<FakePipelines>,
    std::path::PathBuf,
    tempfile::TempDir,
) {
    let assets = tempfile::TempDir::new().expect("a temp dir");
    let lighting = assets.path().join("shaders").join("lighting.wgsl");
    std::fs::create_dir_all(lighting.parent().expect("a parent")).expect("the shader folder");
    std::fs::write(&lighting, "// before").expect("writes");
    let watch = Arc::new(AssetWatch::default());
    watch.watch(assets.path()).expect("watches the assets");
    let mut runtime = Runtime::default();
    runtime.resources.insert(Arc::clone(&watch));
    let problems = Arc::new(Problems::default());
    runtime.resources.insert(Arc::clone(&problems));
    runtime
        .resources
        .insert(Arc::new(ProjectTrustState::new(trust)));
    let pipelines = Arc::new(FakePipelines::default());
    let as_system: Arc<dyn PipelineSystem> = pipelines.clone();
    runtime.resources.insert(as_system);
    let device: Arc<dyn GraphicsDevice> = Arc::new(FakeGpu::new());
    runtime.backends.insert(device);
    std::thread::sleep(Duration::from_millis(150));
    (runtime, problems, pipelines, lighting, assets)
}

/// Whether `module` names the file at `file`, with either separator.
fn names(module: Option<&str>, file: &Path) -> bool {
    let Some(module) = module else {
        return false;
    };
    let tail = format!(
        "shaders/{}",
        file.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    );
    module.replace('\\', "/").ends_with(&tail)
}

/// **A shader overlay a restricted project saves is listed as ignored**:
/// under `ProblemSource::Restricted`, one warning `Shader overlay ignored`
/// whose module is the file, with a note on what to do; the overlay reaches
/// no pipeline system.
#[test]
fn a_restricted_projects_overlay_is_listed_as_ignored() {
    let (runtime, problems, pipelines, lighting, _assets) = project_at(ProjectTrust::Restricted);

    let watch = runtime
        .resources
        .get::<Arc<AssetWatch>>()
        .cloned()
        .expect("the runtime holds the watch");
    std::fs::write(&lighting, "// restricted").expect("edits");
    let mut heard = false;
    run_until(&runtime, || {
        heard |= watch
            .poll_for("restricted_problems_witness")
            .iter()
            .any(|event| event.rel_path.ends_with("lighting.wgsl"));
        heard && !problems.of_source(&ProblemSource::Restricted).is_empty()
    });
    assert!(heard, "the premise: the save reached the watch");

    let listed = problems.of_source(&ProblemSource::Restricted);
    assert_eq!(
        listed.len(),
        1,
        "one problem for the one overlay: {listed:?}"
    );
    let problem = &listed[0];
    assert_eq!(problem.severity, ProblemSeverity::Warning, "a warning");
    assert!(
        problem.message.contains("Shader overlay ignored"),
        "it says the overlay is ignored: {:?}",
        problem.message
    );
    assert!(
        names(problem.module.as_deref(), &lighting),
        "it names the file: {:?}",
        problem.module
    );
    assert!(
        problem.note.as_deref().is_some_and(|note| !note.is_empty()),
        "it says what to do"
    );
    assert!(
        pipelines.overlays().is_empty(),
        "the overlay is not used: {:?}",
        pipelines.overlays()
    );
}
