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

//! The depth passes the shadows lane records, and the slot they reach: one
//! encoder a frame, opened by the family's `#[pass]` output, closed into the
//! `ShadowPassSlot` the engine submits first. The lane never submits.

use khora_core::lane::erased::RunOutcome;
use khora_core::lane::guard::{OutputRefusal, Reason, SinkKind};
use khora_core::math::{Mat4, Vec3};
use khora_core::renderer::api::resource::{BufferId, TextureViewDimension};
use khora_data::render::ResourceId;
use khora_testkit::{FakeGpu, GpuKind, RecordedPass, SetBindGroup};

use super::fixtures::{
    faces, refuse_a_cube_atlas, view_proj, views_of, Scene, Shadows, ATLAS_LIGHTS, HIGH, LOW,
    MEDIUM,
};

/// **The shadow pass reaches the slot the engine submits.** One frame with a
/// shadowed sun: the lane records one depth pass, drawing the scene's mesh,
/// into the one encoder its pass output opened; the `ShadowPassSlot` holds
/// that encoder's finished buffer, as the `ShadowPass` writing the shadow
/// atlas. Nothing reaches the queue: the engine submits passes in the frame
/// graph's order.
#[test]
fn the_shadow_passes_close_into_the_shadow_pass_slot() {
    let mut shadows = Shadows::new();

    let recorded = shadows.record(HIGH, &Scene::new().with_sun(view_proj(1.0)));
    let (_, pass) = recorded.recorded();

    let opened = shadows.device.opened();
    assert_eq!(opened.len(), 1, "one encoder a frame: {opened:?}");
    assert_eq!(pass.command_buffer, opened[0], "the slot holds its buffer");
    assert_eq!(
        shadows.device.finished(),
        vec![opened[0]],
        "the commit finished it"
    );
    assert_eq!(pass.name, "ShadowPass");
    assert_eq!(pass.writes, [ResourceId::ShadowAtlas]);
    assert!(pass.reads.is_empty(), "it reads nothing: {:?}", pass.reads);

    let passes = shadows.device.passes();
    assert_eq!(passes.len(), 1, "one depth pass for one sun: {passes:?}");
    assert_eq!(passes[0].buffer, opened[0], "recorded through that encoder");
    assert!(passes[0].depth.is_some(), "a depth-only pass");
    assert_eq!(passes[0].draws.len(), 1, "the scene's one mesh is drawn");
    assert!(
        shadows.device.submitted().is_empty(),
        "the lane submits nothing: {:?}",
        shadows.device.submitted()
    );
}

/// A point light is six depth passes, one per cube face, each into a face of
/// the cube atlas — never into the 2D atlas.
#[test]
fn a_point_light_records_six_face_passes() {
    let mut shadows = Shadows::new();

    let recorded = shadows.record(
        MEDIUM,
        &Scene::new().with_lamp(Vec3::new(1.0, 2.0, 3.0), 10.0, faces(1.0)),
    );
    recorded.recorded();

    let passes = shadows.device.passes();
    assert_eq!(passes.len(), 6, "six faces: {passes:?}");
    let atlas_2d = views_of(&shadows.device, TextureViewDimension::D2Array);
    assert!(
        passes
            .iter()
            .all(|pass| pass.depth_view().is_some_and(|view| !atlas_2d.contains(&view))),
        "a point light draws into the cube atlas's faces, not the 2D atlas {atlas_2d:?}: {passes:?}"
    );
    let mut targets: Vec<_> = passes
        .iter()
        .map(|pass| pass.depth.map(|depth| (depth.view.0, depth.layer)))
        .collect();
    targets.sort_unstable();
    targets.dedup();
    assert_eq!(targets.len(), 6, "six different faces: {passes:?}");
    assert!(
        passes.iter().all(|pass| pass.draws.len() == 1),
        "each face draws the mesh"
    );
}

/// Two shadowed suns go to two different layers of the 2D atlas.
#[test]
fn two_suns_draw_into_two_layers_of_the_2d_atlas() {
    let mut shadows = Shadows::new();

    let recorded = shadows.record(
        LOW,
        &Scene::new()
            .with_sun(view_proj(1.0))
            .with_sun(view_proj(2.0)),
    );
    recorded.recorded();

    let mut layers: Vec<u32> = shadows
        .device
        .passes()
        .iter()
        .filter_map(|pass| pass.depth.map(|depth| depth.layer))
        .collect();
    layers.sort_unstable();
    assert_eq!(layers, [0, 1], "one layer each");
}

/// The 2D atlas holds `ATLAS_LIGHTS` suns a frame: a fifth one casts no shadow
/// rather than overwriting a layer.
#[test]
fn a_sun_beyond_the_atlas_casts_no_shadow() {
    let mut shadows = Shadows::new();
    let mut scene = Scene::new();
    for k in 0..=ATLAS_LIGHTS {
        scene = scene.with_sun(view_proj(k as f32 + 1.0));
    }

    let recorded = shadows.record(HIGH, &scene);
    let (frame, _) = recorded.recorded();

    assert_eq!(
        shadows.device.passes().len(),
        ATLAS_LIGHTS as usize,
        "one pass per layer, no more"
    );
    assert_eq!(frame.entries.len(), ATLAS_LIGHTS as usize);
    assert!(
        frame.entry(ATLAS_LIGHTS as usize).is_none(),
        "the light past the atlas has no entry"
    );
}

/// **A frame with no caster still closes its pass**, empty: the slot is
/// written every frame, so it never carries a stale pass from an earlier one.
#[test]
fn a_frame_without_casters_closes_an_empty_pass() {
    let mut shadows = Shadows::new();

    let recorded = shadows.record(HIGH, &Scene::new().with_unshadowed_sun());
    let (frame, pass) = recorded.recorded();

    assert!(shadows.device.passes().is_empty(), "nothing to draw");
    assert_eq!(pass.command_buffer, shadows.device.opened()[0]);
    assert!(frame.entries.is_empty(), "no light casts a shadow");
}

/// **A pass that cannot be closed is refused, and commits nothing.** When the
/// encoder does not finish, there is no buffer to submit: the pass output is
/// refused as not closed, and neither the pass slot nor the shadow frame is
/// committed — the lit lanes see no shadow rather than a frame naming entries
/// of an atlas no pass filled.
#[test]
fn an_encoder_that_does_not_finish_commits_no_shadows() {
    let mut shadows = Shadows::new();
    shadows.device = FakeGpu::unfinishable();

    let recorded = shadows.record(HIGH, &Scene::new().with_sun(view_proj(1.0)));

    match &recorded.run.outcome {
        RunOutcome::OutputRefused(refusal) => assert_eq!(
            *refusal,
            OutputRefusal {
                field: "pass",
                sink: SinkKind::Pass,
                reason: Reason::PassNotClosed,
            }
        ),
        other => panic!("expected the pass to be refused as not closed, got {other:?}"),
    }
    assert!(
        recorded.pass.is_none(),
        "no pass in the slot: {:?}",
        recorded.pass
    );
}

/// **A lane error leaves no half pass.** A device refusing the cube atlas
/// makes the lane fail before it records: no encoder is opened, and neither
/// slot holds anything.
#[test]
fn a_refused_atlas_leaves_no_half_pass() {
    let mut shadows = Shadows::new();
    refuse_a_cube_atlas(&shadows.device);

    let recorded = shadows.record(HIGH, &Scene::new().with_sun(view_proj(1.0)));

    assert!(
        matches!(recorded.run.outcome, RunOutcome::Failed(_)),
        "the lane fails: {:?}",
        recorded.run.outcome
    );
    assert!(
        shadows.device.finished().is_empty(),
        "no encoder was finished: {:?}",
        shadows.device.finished()
    );
    assert!(
        recorded.committed_nothing(),
        "a failed frame commits nothing: frame {:?}, pass {:?}",
        recorded.frame,
        recorded.pass
    );
}

/// The label of the ring the lane uploads each mesh's model into.
const MODEL_RING: &str = "Shadow Model Ring";

/// Returns how many models the lane uploaded on `gpu`.
fn models_uploaded(gpu: &FakeGpu) -> usize {
    gpu.made_of(GpuKind::Buffer)
        .iter()
        .filter(|made| made.label.starts_with(MODEL_RING))
        .map(|ring| gpu.writes_to(BufferId(ring.id)).len())
        .sum()
}

/// Returns the models `pass` bound for its draws, in order.
fn models(pass: &RecordedPass) -> Vec<&SetBindGroup> {
    pass.bind_groups
        .iter()
        .filter(|set| set.group == 1)
        .collect()
}

/// **Each caster's model is uploaded once a frame**, however many passes draw
/// it: a sun and a point light are seven passes over the same three meshes,
/// and every pass binds each mesh to the one upload.
#[test]
fn each_mesh_is_uploaded_once_for_every_pass() {
    let mut shadows = Shadows::new();
    let scene = Scene::new()
        .with_mesh(Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)))
        .with_mesh(Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0)))
        .with_sun(view_proj(1.0))
        .with_lamp(Vec3::new(1.0, 2.0, 3.0), 10.0, faces(1.0));

    shadows.record(HIGH, &scene).recorded();

    let passes = shadows.device.passes();
    assert_eq!(passes.len(), 7, "one sun pass, six faces: {passes:?}");
    assert!(
        passes.iter().all(|pass| pass.draws.len() == 3),
        "every pass draws the three meshes: {passes:?}"
    );
    assert_eq!(
        models_uploaded(&shadows.device),
        3,
        "one model upload per mesh"
    );
    assert!(
        passes.iter().all(|pass| models(pass) == models(&passes[0])),
        "every pass binds the same uploads: {passes:?}"
    );
}

/// **A frame with no caster uploads no model**: nothing will draw it.
#[test]
fn a_frame_without_casters_uploads_no_model() {
    let mut shadows = Shadows::new();

    shadows
        .record(HIGH, &Scene::new().with_unshadowed_sun())
        .recorded();

    assert_eq!(models_uploaded(&shadows.device), 0);
}

/// **A mesh whose transform has no inverse casts no shadow**, in any pass,
/// and the others still do.
#[test]
fn a_mesh_without_an_inverse_casts_no_shadow() {
    let mut shadows = Shadows::new();
    let scene = Scene::new()
        .with_mesh(Mat4::from_scale(Vec3::new(1.0, 0.0, 1.0)))
        .with_lamp(Vec3::new(1.0, 2.0, 3.0), 10.0, faces(1.0));

    shadows.record(MEDIUM, &scene).recorded();

    let passes = shadows.device.passes();
    assert_eq!(passes.len(), 6);
    assert!(
        passes.iter().all(|pass| pass.draws.len() == 1),
        "only the invertible mesh: {passes:?}"
    );
}

/// **Every point light draws into its own six layers of the cube atlas, with
/// the frame's one draw list**: a sun and two lamps are thirteen passes, the
/// lamps' twelve into cube layers 0 to 11, each binding the same uploads.
#[test]
fn two_point_lights_draw_into_their_own_cube_layers_with_the_frames_draws() {
    let mut shadows = Shadows::new();
    let scene = Scene::new()
        .with_mesh(Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)))
        .with_sun(view_proj(1.0))
        .with_lamp(Vec3::new(1.0, 2.0, 3.0), 10.0, faces(1.0))
        .with_lamp(Vec3::new(-1.0, 2.0, 3.0), 10.0, faces(2.0));

    shadows.record(HIGH, &scene).recorded();

    let passes = shadows.device.passes();
    assert_eq!(passes.len(), 13, "one sun pass, twelve faces: {passes:?}");
    let atlas_2d = views_of(&shadows.device, TextureViewDimension::D2Array);
    let mut cube_layers: Vec<u32> = (passes.iter())
        .filter(|pass| {
            pass.depth_view()
                .is_some_and(|view| !atlas_2d.contains(&view))
        })
        .filter_map(|pass| pass.depth.map(|depth| depth.layer))
        .collect();
    cube_layers.sort_unstable();
    assert_eq!(cube_layers, (0..12).collect::<Vec<u32>>(), "{passes:?}");
    assert!(
        passes
            .iter()
            .all(|pass| pass.draws.len() == 2 && models(pass) == models(&passes[0])),
        "every pass draws both meshes through the one upload each: {passes:?}"
    );
    assert_eq!(models_uploaded(&shadows.device), 2);
}
