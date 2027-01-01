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

//! What a render lane does when the device or the pipeline system refuses
//! something it asks for: the frame fails, and whatever the lane built before
//! the refusal is kept for the retry or given back — never leaked, never
//! destroyed twice. A material variant whose pipeline is refused leaves the
//! rest of the frame drawn.

use khora_core::gpu::GpuSetup;
use khora_core::lane::erased::RunOutcome;
use khora_core::lane::io::FrameId;
use khora_testkit::{FakeGpu, FakePipelines, LANE_OWNED};

use super::fixtures::{record, Renderer, Scene, Surface, EVERY_LANE, LIT_LANES};
use crate::gpu_checks::assert_everything_released;

/// A frame every lane draws something in: a camera, an opaque and a blended
/// mesh, a light of each kind, a shadow frame.
fn busy_scene() -> Scene {
    Scene::new()
        .with_mesh(Surface::OPAQUE, 2.0)
        .with_mesh(Surface::BLENDED, 4.0)
        .with_suns(1)
        .with_lamps(1)
        .with_spots(1)
        .with_shadow_frame()
}

/// **A device refusing any one creation of a lane's first frame leaks
/// nothing.** For each lane, the first frame is run once on a device that
/// refuses its `n`-th creation, for every `n` the frame makes, then once
/// more on a device that refuses nothing, then shut down: every object the
/// lane made is given back exactly once.
#[test]
fn a_refused_creation_on_the_first_frame_leaks_nothing() {
    let scene = busy_scene();
    for which in EVERY_LANE {
        let mut clean = Renderer::new(which);
        clean.record(&scene).recorded();
        let creations = clean.device.asked(&LANE_OWNED);
        assert!(
            creations > 0,
            "{which:?} makes something on its first frame"
        );

        for n in 1..=creations {
            let mut renderer = Renderer::new(which);
            renderer.device.refuse_the(n, &LANE_OWNED);
            let refused = renderer.record(&scene);
            assert!(
                matches!(refused.run.outcome, RunOutcome::Failed(_)),
                "{which:?}: refusing creation {n} fails the frame: {:?}",
                refused.run.outcome
            );
            renderer.record(&scene);
            renderer.shut_down();

            assert_everything_released(&renderer.device);
        }
    }
}

/// **A refused pipeline at prepare fails the frame and keeps what was built
/// for the retry.** The pipeline system refuses every render pipeline for
/// two frames: both fail, committing no scene pass. Once it answers, the
/// next frame records, and the lane made no more device objects across the
/// refusals than one clean first frame makes.
#[test]
fn a_refused_pipeline_at_prepare_keeps_what_was_built_for_the_retry() {
    let scene = busy_scene();
    for which in EVERY_LANE {
        let mut clean = Renderer::new(which);
        clean.record(&scene).recorded();

        let mut renderer = Renderer::new(which);
        for (_, spec) in clean.pipelines.pipelines() {
            renderer.pipelines.refuse(spec.shader);
        }
        for _ in 0..2 {
            let refused = renderer.record(&scene);
            assert!(
                matches!(refused.run.outcome, RunOutcome::Failed(_)),
                "{which:?}: a refused pipeline fails the frame: {:?}",
                refused.run.outcome
            );
            assert!(
                refused.scene.is_none(),
                "{which:?}: a failed frame commits no scene pass"
            );
        }
        renderer.pipelines.refuse_nothing();
        renderer.record(&scene).recorded();
        assert_eq!(
            renderer.device.made().len(),
            clean.device.made().len(),
            "{which:?}: the refusals built nothing twice"
        );
        renderer.shut_down();
        assert_everything_released(&renderer.device);
    }
}

/// **A material variant whose pipeline is refused leaves the rest of the
/// frame drawn.** The pipeline system refuses blended pipelines: a lit
/// lane's frame over an opaque and a blended mesh still records, drawing the
/// opaque mesh in its scene pass.
#[test]
fn a_refused_variant_pipeline_leaves_the_rest_of_the_frame_drawn() {
    let scene = busy_scene();
    for which in LIT_LANES {
        let device = FakeGpu::new();
        let pipelines = FakePipelines::default();
        pipelines.refuse_pipelines(|spec| spec.color_targets.iter().any(|t| t.blend.is_some()));
        let mut lane = which.lane();

        let recorded = record(lane.as_mut(), &device, &pipelines, FrameId(1), &scene);

        let (scene_pass, _) = recorded.recorded();
        let draws: usize = device
            .passes_into(scene_pass.command_buffer)
            .iter()
            .map(|pass| pass.draws.len())
            .sum();
        assert_eq!(draws, 1, "{which:?}: the opaque mesh is drawn");
        lane.shutdown(&mut GpuSetup::new(&device).with_pipelines(&pipelines));
    }
}
