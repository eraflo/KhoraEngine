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

//! The texture residency's copies: each form a texture is read in is an upload
//! of its own, in its own format, holding its full mip chain drawn on the GPU
//! by the form's downsample entry and submitted before the make returns; what
//! each copy gives back, and what a make the device or the pipeline system
//! refuses leaves behind.

use std::sync::Arc;

use khora_core::math::Extent3D;
use khora_core::renderer::api::command::{BindingType, TextureSampleType, TextureViewDimension};
use khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureFormat, TextureUsage,
};
use khora_core::renderer::api::util::ShaderStageFlags;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{Form, Residency, ResidencyError};
use khora_core::Runtime;

use super::{GpuTexture, TextureForm, TextureOnGpu, TextureReach};
use crate::gpu::tests::device::{
    Call, CreatedTexture, CreatedView, Destroyed, RecordedPass, RecordingDevice,
};
use crate::gpu::tests::pipelines::RecordingPipelines;

/// The logical name of the shader every mip level is drawn with.
const MIP_DOWNSAMPLE: &str = "khora::pipelines::mip_downsample";

/// A decoded texture of `width` × `height` in `format`, as the image decoder hands it over.
fn texture_sized(format: TextureFormat, width: u32, height: u32) -> CpuTexture {
    CpuTexture {
        pixels: vec![255; (width * height * format.bytes_per_pixel()) as usize],
        size: Extent3D {
            width,
            height,
            depth_or_array_layers: 1,
        },
        format,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
    }
}

/// A decoded 8-bit RGBA texture of `width` × `height`.
fn rgba8_texture(width: u32, height: u32) -> CpuTexture {
    texture_sized(TextureFormat::Rgba8Unorm, width, height)
}

/// Makes `source`'s copy in `form` on `device` and `pipelines`.
fn make_on(
    device: &RecordingDevice,
    pipelines: &RecordingPipelines,
    source: &CpuTexture,
    form: TextureForm,
) -> Result<GpuTexture, ResidencyError> {
    let mut reach = TextureReach { device, pipelines };
    TextureOnGpu::make(
        khora_core::asset::AssetUUID::new(),
        source,
        form,
        &mut reach,
    )
}

/// Makes `source`'s copy in `form`, which the device and the pipeline system accept.
fn made(
    device: &RecordingDevice,
    pipelines: &RecordingPipelines,
    source: &CpuTexture,
    form: TextureForm,
) -> GpuTexture {
    make_on(device, pipelines, source, form)
        .unwrap_or_else(|refusal| panic!("the {form:?} copy is made: {refusal:?}"))
}

/// A runtime whose graphics device is `device`, with a pipeline system.
fn runtime_on(device: RecordingDevice) -> Runtime {
    let mut runtime = Runtime::default();
    runtime
        .backends
        .insert(Arc::new(device) as Arc<dyn GraphicsDevice>);
    runtime
        .resources
        .insert(Arc::new(RecordingPipelines::default()) as Arc<dyn PipelineSystem>);
    runtime
}

/// The texture `copy` holds, as the device created it.
fn texture_of(device: &RecordingDevice, copy: &GpuTexture) -> CreatedTexture {
    device
        .textures()
        .into_iter()
        .find(|texture| texture.id == copy.texture)
        .unwrap_or_else(|| panic!("the device created the copy's texture {:?}", copy.texture))
}

/// The render passes writing a level of `copy`'s texture, in the order begun.
fn chain_of(device: &RecordingDevice, copy: &GpuTexture) -> Vec<RecordedPass> {
    device
        .passes()
        .into_iter()
        .filter(|pass| {
            pass.attachments
                .iter()
                .any(|attachment| device.texture_of_view(attachment.view) == Some(copy.texture))
        })
        .collect()
}

/// The texture views the bind groups set in `pass` bind.
fn views_read_in(device: &RecordingDevice, pass: &RecordedPass) -> Vec<CreatedView> {
    let groups = device.created_bind_groups();
    pass.bind_groups
        .iter()
        .flat_map(|(_, id)| {
            groups
                .iter()
                .filter(move |group| group.id == *id)
                .flat_map(|group| group.entries.iter().filter_map(|entry| entry.view))
        })
        .map(|view| {
            device
                .view(view)
                .unwrap_or_else(|| panic!("the bound view {view:?} was made on this device"))
        })
        .collect()
}

/// The level `pass` writes: its one colour attachment's mip level.
fn level_written(pass: &RecordedPass) -> u32 {
    match pass.attachments.as_slice() {
        [attachment] => attachment.base_mip_level,
        attachments => panic!("a mip pass writes one attachment, not {attachments:?}"),
    }
}

/// Asserts every texture, view and bind group the device made was given back, and nothing was submitted.
fn assert_nothing_left(device: &RecordingDevice, when: &str) {
    let destroyed = device.destroyed();
    for texture in device.textures() {
        assert!(
            destroyed.contains(&Destroyed::Texture(texture.id)),
            "{when}: the texture {:?} is given back",
            texture.id
        );
    }
    for view in device.views() {
        assert!(
            destroyed.contains(&Destroyed::View(view.view)),
            "{when}: the view {:?} is given back",
            view.view
        );
    }
    for group in device.created_bind_groups() {
        assert!(
            destroyed.contains(&Destroyed::BindGroup(group.id)),
            "{when}: the bind group {:?} is given back",
            group.id
        );
    }
    assert!(
        device.submitted().is_empty(),
        "{when}: nothing is submitted: {:?}",
        device.submitted()
    );
}

// --- The mip chain ----------------------------------------------------------

/// **A texture copy holds its full mip chain.**
///
/// A 256 × 256 texture is made with 9 levels and may be rendered to; level 0
/// is uploaded and each level after it is drawn by one render pass, which
/// writes that level and reads the level above it alone, bound at 0 on a
/// layout of one unfiltered float texture read by the fragment stage. The
/// copy's view covers every level.
#[test]
fn a_texture_copy_holds_its_full_mip_chain() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let copy = made(
        &device,
        &pipelines,
        &rgba8_texture(256, 256),
        TextureForm::Linear,
    );

    let texture = texture_of(&device, &copy);
    assert_eq!(texture.mip_level_count, 9, "log2(256) + 1 levels");
    assert!(
        texture.usage.contains(
            TextureUsage::TEXTURE_BINDING
                | TextureUsage::COPY_DST
                | TextureUsage::RENDER_ATTACHMENT
        ),
        "the texture is sampled, written and rendered to: {:?}",
        texture.usage
    );
    let passes = chain_of(&device, &copy);
    assert_eq!(passes.len(), 8, "one pass per level after the first");
    for (level, pass) in (1..).zip(&passes) {
        assert_eq!(
            level_written(pass),
            level,
            "pass {level} writes level {level}"
        );
        let read = views_read_in(&device, pass);
        let [source] = read.as_slice() else {
            panic!("pass {level} reads one view: {read:?}");
        };
        assert_eq!(
            (
                source.texture,
                source.base_mip_level,
                source.mip_level_count
            ),
            (copy.texture, level - 1, Some(1)),
            "pass {level} reads level {} of the texture alone",
            level - 1
        );
        assert_eq!(
            pass.draws,
            vec![(0..3, 0..1)],
            "pass {level} draws one full-screen triangle"
        );
    }
    let layouts = pipelines.inline_layouts();
    let [(_, entries)] = layouts.as_slice() else {
        panic!("the chain binds its source on one layout: {layouts:?}");
    };
    let [entry] = entries.as_slice() else {
        panic!("the layout holds the source texture alone: {entries:?}");
    };
    assert!(
        entry.binding == 0
            && entry.visibility.contains(ShaderStageFlags::FRAGMENT)
            && matches!(
                entry.ty,
                BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                }
            ),
        "the source is one unfiltered 2D float texture at 0, read by the fragment stage: {entry:?}"
    );
    let whole = device.view(copy.view).expect("the copy's view was made");
    assert_eq!(
        (whole.texture, whole.base_mip_level, whole.mip_level_count),
        (copy.texture, 0, None),
        "the copy's view covers every level"
    );
}

/// **A one-pixel texture has one level.**
///
/// There is nothing to downsample: no pass is drawn, and no encoder is made
/// or submitted.
#[test]
fn a_one_pixel_texture_has_one_level() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let copy = made(
        &device,
        &pipelines,
        &rgba8_texture(1, 1),
        TextureForm::Linear,
    );

    assert_eq!(texture_of(&device, &copy).mip_level_count, 1);
    assert!(device.passes().is_empty(), "no pass: {:?}", device.passes());
    assert_eq!(device.encoders(), 0, "no encoder is made");
    assert!(device.submitted().is_empty(), "nothing is submitted");
}

/// **A non-square texture halves down to one pixel.**
///
/// 300 × 20 has `floor(log2 300) + 1` = 9 levels: its short side stays at one
/// pixel while the long one goes on halving, and the last pass writes level 8.
#[test]
fn a_non_square_texture_halves_down_to_one_pixel() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let copy = made(
        &device,
        &pipelines,
        &rgba8_texture(300, 20),
        TextureForm::Linear,
    );

    assert_eq!(texture_of(&device, &copy).mip_level_count, 9);
    let passes = chain_of(&device, &copy);
    assert_eq!(passes.len(), 8, "one pass per level after the first");
    assert_eq!(
        passes.last().map(level_written),
        Some(8),
        "the last pass writes the one-pixel level"
    );
}

/// **The mip passes are submitted once, before the make returns.**
///
/// Every level is recorded on one encoder, finished and submitted once. The
/// views of single levels and the bind groups the passes read are given back
/// after that submission; the copy's own view and its texture stay.
#[test]
fn the_mip_passes_are_submitted_once_before_the_make_returns() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let copy = made(
        &device,
        &pipelines,
        &rgba8_texture(8, 8),
        TextureForm::Linear,
    );

    assert_eq!(device.encoders(), 1, "one encoder for every level");
    let passes = chain_of(&device, &copy);
    assert_eq!(passes.len(), 3, "the premise: 8 × 8 has 4 levels");
    assert!(
        passes.iter().all(|pass| pass.encoder == 0),
        "every level is recorded on the one encoder"
    );
    let finished = device.finished();
    let [(0, buffer)] = finished.as_slice() else {
        panic!("the encoder is finished once: {finished:?}");
    };
    assert_eq!(
        device.submitted(),
        vec![*buffer],
        "its command buffer is submitted once, by the time the make returns"
    );
    let calls = device.calls();
    let submitted_at = calls
        .iter()
        .position(|call| *call == Call::Submit(*buffer))
        .expect("the submission is recorded");
    let given_back_after_the_submission = |what: Destroyed| {
        calls
            .iter()
            .position(|call| *call == Call::Destroy(what))
            .is_some_and(|at| at > submitted_at)
    };
    let level_views: Vec<CreatedView> = device
        .views()
        .into_iter()
        .filter(|view| view.view != copy.view)
        .collect();
    assert!(
        !level_views.is_empty(),
        "the premise: the passes read views of single levels"
    );
    for view in &level_views {
        assert!(
            given_back_after_the_submission(Destroyed::View(view.view)),
            "the view of level {} is given back after the submission: {calls:?}",
            view.base_mip_level
        );
    }
    let groups = device.created_bind_groups();
    assert!(
        !groups.is_empty(),
        "the premise: the passes bind their source"
    );
    for group in &groups {
        assert!(
            given_back_after_the_submission(Destroyed::BindGroup(group.id)),
            "the bind group {:?} is given back after the submission: {calls:?}",
            group.id
        );
    }
    let destroyed = device.destroyed();
    assert!(
        !destroyed.contains(&Destroyed::View(copy.view))
            && !destroyed.contains(&Destroyed::Texture(copy.texture)),
        "the copy's view and texture stay: {destroyed:?}"
    );
}

// --- The forms ----------------------------------------------------------------

/// **Each form of a texture is a copy of its own.**
///
/// No form is derived from another, on any device: a view shares its
/// texture's mips, and one chain cannot be filtered right for colour and for
/// data. So the linear, sRGB and normal forms of one texture are three uploads
/// — `Rgba8Unorm`, `Rgba8UnormSrgb`, `Rgba8Unorm` — asking for no view format,
/// each owning its texture and holding its own chain.
#[test]
fn each_form_of_a_texture_is_a_copy_of_its_own() {
    assert_eq!(
        TextureForm::ALL,
        &[TextureForm::Linear, TextureForm::Srgb, TextureForm::Normal]
    );
    assert_eq!(TextureForm::BASE, TextureForm::Linear);
    assert_eq!(TextureForm::Linear.label(), "", "the base form's label");
    assert_eq!(TextureForm::Srgb.label(), "srgb");
    assert_eq!(TextureForm::Normal.label(), "normal");
    for (runtime, case) in [
        (
            runtime_on(RecordingDevice::default()),
            "a device with view formats",
        ),
        (
            runtime_on(RecordingDevice::without_view_formats()),
            "a device without view formats",
        ),
        (Runtime::default(), "no device"),
    ] {
        for &form in TextureForm::ALL {
            assert_eq!(
                TextureOnGpu::derives(form, &runtime),
                None,
                "{case}: the {form:?} form is made from the decoded texture"
            );
        }
    }

    for (device, case) in [
        (RecordingDevice::default(), "a device with view formats"),
        (
            RecordingDevice::without_view_formats(),
            "a device without view formats",
        ),
    ] {
        let pipelines = RecordingPipelines::default();
        let source = rgba8_texture(4, 4);
        let expected = [
            (TextureForm::Linear, TextureFormat::Rgba8Unorm),
            (TextureForm::Srgb, TextureFormat::Rgba8UnormSrgb),
            (TextureForm::Normal, TextureFormat::Rgba8Unorm),
        ];

        let copies = expected.map(|(form, _)| made(&device, &pipelines, &source, form));

        assert_eq!(
            device.textures().len(),
            3,
            "{case}: an upload per form: {:?}",
            device.textures()
        );
        for ((form, format), copy) in expected.iter().zip(&copies) {
            let texture = texture_of(&device, copy);
            assert_eq!(
                texture.format, *format,
                "{case}: the {form:?} form's upload"
            );
            assert_eq!(
                copy.format, *format,
                "{case}: the {form:?} copy records its upload's format"
            );
            assert!(
                texture.view_formats.is_empty(),
                "{case}: the {form:?} upload asks for no view format: {:?}",
                texture.view_formats
            );
            assert_eq!(
                device.texture_of_view(copy.view),
                Some(copy.texture),
                "{case}: the {form:?} copy's view is of its own upload"
            );
            assert_eq!(
                (texture.mip_level_count, chain_of(&device, copy).len()),
                (3, 2),
                "{case}: the {form:?} copy holds its own chain"
            );
        }
    }
}

/// **A colour texture is downsampled by the colour entry, in its own format.**
///
/// The sRGB form's levels are drawn by `fs_mip` into an `Rgba8UnormSrgb`
/// target, so the hardware decodes, filters in linear light and encodes.
#[test]
fn a_colour_texture_is_downsampled_by_the_colour_entry_in_its_own_format() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let copy = made(&device, &pipelines, &rgba8_texture(4, 4), TextureForm::Srgb);

    let given = pipelines.pipelines();
    assert!(!given.is_empty(), "the chain asks for its pipeline");
    for (spec, _) in &given {
        assert_eq!(spec.shader, MIP_DOWNSAMPLE);
        assert_eq!(spec.fs_entry, Some("fs_mip"), "the colour entry");
        assert_eq!(
            spec.color_targets.first().map(|target| target.format),
            Some(TextureFormat::Rgba8UnormSrgb),
            "drawn into the sRGB form's own format"
        );
    }
    let ids: Vec<_> = given.iter().map(|(_, id)| *id).collect();
    for pass in chain_of(&device, &copy) {
        assert!(
            !pass.pipelines.is_empty() && pass.pipelines.iter().all(|id| ids.contains(id)),
            "each pass draws with the colour pipeline: {pass:?}"
        );
    }
}

/// **A normal map is downsampled by the normal entry.**
///
/// The normal form's levels are drawn by `fs_mip_normal`, which renormalises,
/// into an `Rgba8Unorm` target; the linear form of the same texture is drawn
/// by the plain `fs_mip`.
#[test]
fn a_normal_map_is_downsampled_by_the_normal_entry() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let copy = made(
        &device,
        &pipelines,
        &rgba8_texture(4, 4),
        TextureForm::Normal,
    );

    let given = pipelines.pipelines();
    assert!(!given.is_empty(), "the chain asks for its pipeline");
    for (spec, _) in &given {
        assert_eq!(spec.shader, MIP_DOWNSAMPLE);
        assert_eq!(spec.fs_entry, Some("fs_mip_normal"), "the normal entry");
        assert_eq!(
            spec.color_targets.first().map(|target| target.format),
            Some(TextureFormat::Rgba8Unorm),
            "drawn into the normal form's own format"
        );
    }
    let ids: Vec<_> = given.iter().map(|(_, id)| *id).collect();
    for pass in chain_of(&device, &copy) {
        assert!(
            !pass.pipelines.is_empty() && pass.pipelines.iter().all(|id| ids.contains(id)),
            "each pass draws with the normal pipeline: {pass:?}"
        );
    }

    let linear = RecordingPipelines::default();
    made(&device, &linear, &rgba8_texture(4, 4), TextureForm::Linear);
    assert!(
        linear
            .pipelines()
            .iter()
            .all(|(spec, _)| spec.fs_entry == Some("fs_mip")),
        "the linear form is drawn by the plain entry: {:?}",
        linear.pipelines()
    );
}

/// **An sRGB copy keeps a source format that has no sRGB twin.**
///
/// A half-float texture has no sRGB format: its sRGB form is uploaded in the
/// source's own format.
#[test]
fn an_srgb_copy_keeps_a_format_with_no_srgb_twin() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());

    let srgb = made(
        &device,
        &pipelines,
        &texture_sized(TextureFormat::Rgba16Float, 2, 1),
        TextureForm::Srgb,
    );

    assert_eq!(
        texture_of(&device, &srgb).format,
        TextureFormat::Rgba16Float,
        "uploaded in the source's format"
    );
    assert_eq!(
        srgb.format,
        TextureFormat::Rgba16Float,
        "the copy records its upload's format"
    );
}

// --- Release --------------------------------------------------------------------

/// **Releasing each form gives back its view and its texture.**
///
/// Each form owns its upload; what its chain made was given back when it was
/// made, so the release gives back exactly the view and the texture.
#[test]
fn releasing_each_form_gives_back_its_view_and_its_texture() {
    for &form in TextureForm::ALL {
        let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());
        let copy = made(&device, &pipelines, &rgba8_texture(4, 4), form);
        let before = device.destroyed().len();

        let mut reach = TextureReach {
            device: &device,
            pipelines: &pipelines,
        };
        TextureOnGpu::release(&copy, &mut reach);

        assert_eq!(
            device.destroyed().split_off(before),
            vec![Destroyed::View(copy.view), Destroyed::Texture(copy.texture)],
            "the {form:?} copy gives back its view and its texture"
        );
    }
}

// --- Refusals ---------------------------------------------------------------------

/// **A texture whose pixels are refused gives its upload back.**
///
/// The make is all or nothing: a refused copy is asked again on the next
/// run, and an upload kept on each refusal would pile up on the device.
#[test]
fn a_texture_whose_pixels_are_refused_gives_its_upload_back() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());
    device.refuse_texture_writes(true);

    let made = make_on(
        &device,
        &pipelines,
        &rgba8_texture(2, 1),
        TextureForm::Linear,
    );

    assert!(made.is_err(), "the refused write refuses the copy");
    assert_eq!(
        device.textures().len(),
        1,
        "the premise: the texture was made"
    );
    assert_nothing_left(&device, "a refused write");
}

/// **A texture whose views are refused gives its upload back.**
#[test]
fn a_texture_whose_view_is_refused_gives_its_upload_back() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());
    device.refuse_views(true);

    let made = make_on(
        &device,
        &pipelines,
        &rgba8_texture(2, 1),
        TextureForm::Linear,
    );

    assert!(made.is_err(), "the refused view refuses the copy");
    assert_eq!(
        device.textures().len(),
        1,
        "the premise: the texture was made"
    );
    assert_nothing_left(&device, "a refused view");
}

/// **A refused mip pass refuses the copy and frees what it made.**
///
/// The device refuses the render pass writing level 3 of a 256 × 256 texture:
/// the make is refused, the texture and every view and bind group the chain
/// made are given back, and nothing is submitted.
#[test]
fn a_refused_mip_pass_refuses_the_copy_and_frees_what_it_made() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());
    device.refuse_pass_writing(3);

    let made = make_on(
        &device,
        &pipelines,
        &rgba8_texture(256, 256),
        TextureForm::Linear,
    );

    assert!(made.is_err(), "the refused pass refuses the copy");
    assert_eq!(
        device.textures().len(),
        1,
        "the premise: the texture was made"
    );
    assert!(
        device.passes().iter().any(|pass| level_written(pass) == 2),
        "the premise: the levels before the refused one were recorded"
    );
    assert_nothing_left(&device, "a refused mip pass");
}

/// **A refused mip pipeline refuses the copy and frees the texture.**
///
/// The pipeline system refuses the downsample pipeline: the make is refused
/// and whatever it made is given back, the texture first of all.
#[test]
fn a_refused_mip_pipeline_refuses_the_copy_and_frees_the_texture() {
    let (device, pipelines) = (RecordingDevice::default(), RecordingPipelines::default());
    pipelines.refuse_pipelines(true);

    let made = make_on(
        &device,
        &pipelines,
        &rgba8_texture(4, 4),
        TextureForm::Linear,
    );

    assert!(made.is_err(), "the refused pipeline refuses the copy");
    assert_eq!(
        device.textures().len(),
        1,
        "the premise: the texture was made"
    );
    assert_nothing_left(&device, "a refused mip pipeline");
}
