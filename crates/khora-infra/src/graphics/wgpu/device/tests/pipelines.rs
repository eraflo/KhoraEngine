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
//! The device's pipelines on a real adapter: one replaced is used by whoever
//! names its id, one wgpu refuses is never handed out nor put in place. Without
//! any adapter each test logs why and returns.

use std::borrow::Cow;
use std::fmt::Debug;
use std::sync::mpsc;

use khora_core::math::LinearRgba;
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupEntry, BindGroupId, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BufferBindingType, ComputePassDescriptor, LoadOp,
    Operations, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
};
use khora_core::renderer::api::pipeline::state::ColorWrites;
use khora_core::renderer::api::pipeline::{
    ColorTargetStateDescriptor, ComputePipelineDescriptor, ComputePipelineId, LayoutKey,
    LayoutSpec, MultisampleStateDescriptor, PipelineLayoutDescriptor, PipelineLayoutId,
    PipelineSpec, PrimitiveStateDescriptor, RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, BufferUsage, ImageAspect, SampleCount, TextureFormat, TextureId,
    TextureUsage, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{
    ShaderModuleDescriptor, ShaderModuleId, ShaderSourceData, ShaderVariantKey,
};
use khora_core::renderer::api::util::ShaderStageFlags;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::{GraphicsDevice, PipelineError, ResourceError};

use super::texture_copy::SIDE;
use crate::graphics::wgpu::pipeline_system::WgpuPipelineSystem;
use crate::graphics::wgpu::tests::gpu::Gpu;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// The size of the buffer a [`Store`] writes, one `u32`.
const WORD: u64 = 4;

/// Returns a shader painting every pixel of its target in `color`, each channel 0 or 255.
fn paint_source(color: [u8; 4]) -> String {
    let [r, g, b, a] = color.map(|channel| f32::from(channel) / 255.0);
    format!(
        "@vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {{
             let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
             return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
         }}
         @fragment fn fs_main() -> @location(0) vec4<f32> {{
             return vec4<f32>({r:?}, {g:?}, {b:?}, {a:?});
         }}"
    )
}

/// Returns a shader that composes and has no entry point, as a file read while
/// it is being written.
fn unfinished_source() -> String {
    "fn half_written() -> f32 { return 1.0; }".to_owned()
}

fn module(device: &dyn GraphicsDevice, source: String) -> ShaderModuleId {
    device
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("pipeline test module"),
            source: ShaderSourceData::Wgsl(Cow::Owned(source)),
        })
        .expect("the device makes the module")
}

/// Makes the module of a shader painting its target in `color`.
pub(super) fn painting(device: &dyn GraphicsDevice, color: [u8; 4]) -> ShaderModuleId {
    module(device, paint_source(color))
}

/// Makes a module without any entry point.
pub(super) fn unfinished(device: &dyn GraphicsDevice) -> ShaderModuleId {
    module(device, unfinished_source())
}

/// Returns the only target a painting pipeline has.
fn rgba8_target() -> ColorTargetStateDescriptor {
    ColorTargetStateDescriptor {
        format: TextureFormat::Rgba8Unorm,
        blend: None,
        write_mask: ColorWrites::ALL,
    }
}

/// Returns the state of a pipeline drawing one sample per pixel.
fn one_sample() -> MultisampleStateDescriptor {
    MultisampleStateDescriptor {
        count: SampleCount::X1,
        mask: !0,
        alpha_to_coverage_enabled: false,
    }
}

/// Returns the descriptor of a pipeline painting an RGBA8 target with `module`.
pub(super) fn paint_descriptor(module: ShaderModuleId) -> RenderPipelineDescriptor<'static> {
    RenderPipelineDescriptor {
        label: Some(Cow::Borrowed("paint")),
        vertex_shader_module: module,
        vertex_entry_point: Cow::Borrowed("vs_main"),
        fragment_shader_module: Some(module),
        fragment_entry_point: Some(Cow::Borrowed("fs_main")),
        vertex_buffers_layout: Cow::Borrowed(&[]),
        layout: None,
        primitive_state: PrimitiveStateDescriptor::default(),
        depth_stencil_state: None,
        color_target_states: Cow::Owned(vec![rgba8_target()]),
        multisample_state: one_sample(),
    }
}

/// Makes a view of the whole of `texture`.
fn view_of(device: &dyn GraphicsDevice, texture: TextureId) -> TextureViewId {
    device
        .create_texture_view(
            texture,
            &TextureViewDescriptor {
                label: Some(Cow::Borrowed("pipeline test view")),
                format: None,
                dimension: None,
                aspect: ImageAspect::All,
                base_mip_level: 0,
                mip_level_count: None,
                base_array_layer: 0,
                array_layer_count: None,
            },
        )
        .expect("the device makes the view")
}

/// Makes a black target of [`SIDE`] pixels, and its view.
fn target(gpu: &Gpu) -> (TextureId, TextureViewId) {
    let usage = TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC | TextureUsage::COPY_DST;
    let texture = gpu.texture(usage, |_, _| BLACK);
    (texture, view_of(&gpu.device, texture))
}

/// Returns the one attachment of a pass over `view`, cleared to black.
fn cleared(view: &TextureViewId) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(LinearRgba::BLACK),
            store: StoreOp::Store,
        },
        base_array_layer: 0,
        base_mip_level: 0,
    }
}

/// Clears `view`, draws over it with `pipeline` and submits.
pub(super) fn draw(device: &dyn GraphicsDevice, view: TextureViewId, pipeline: RenderPipelineId) {
    let colors = [cleared(&view)];
    let mut encoder = device.create_command_encoder(Some("pipeline test draw"));
    {
        let mut pass = encoder
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("pipeline test draw"),
                color_attachments: &colors,
                depth_stencil_attachment: None,
            })
            .expect("the pass is begun");
        pass.set_pipeline(&pipeline);
        pass.draw(0..3, 0..1);
    }
    device.submit_command_buffer(encoder.finish().expect("the encoder finishes"));
}

/// Draws with `pipeline` over a target of its own and returns its colours, each
/// run of equal texels once: a target painted whole holds one.
fn drawn(gpu: &Gpu, pipeline: RenderPipelineId) -> Vec<[u8; 4]> {
    let (texture, view) = target(gpu);
    draw(&gpu.device, view, pipeline);
    let mut colors = gpu.read(texture);
    colors.dedup();
    colors
}

/// A buffer of one word a compute pipeline writes, with what binds it.
pub(super) struct Store {
    buffer: BufferId,
    group: BindGroupId,
    layout: PipelineLayoutId,
}

impl Store {
    /// Makes the buffer, holding zero, and its bind group.
    pub(super) fn new(device: &dyn GraphicsDevice) -> Self {
        let buffer = device
            .create_buffer_with_data(
                &BufferDescriptor {
                    label: Some(Cow::Borrowed("pipeline test store")),
                    size: WORD,
                    usage: BufferUsage::STORAGE | BufferUsage::COPY_SRC,
                    mapped_at_creation: false,
                },
                &[0; WORD as usize],
            )
            .expect("the device makes the buffer");
        let group_layout = device
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("pipeline test store"),
                entries: &[BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStageFlags::COMPUTE,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                }],
            })
            .expect("the device makes the bind group layout");
        let group = device
            .create_bind_group(&BindGroupDescriptor {
                label: Some("pipeline test store"),
                layout: group_layout,
                entries: &[BindGroupEntry::buffer(0, buffer, 0, None)],
            })
            .expect("the device makes the bind group");
        let layout = device
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some(Cow::Borrowed("pipeline test store")),
                bind_group_layouts: &[group_layout],
            })
            .expect("the device makes the pipeline layout");
        Self {
            buffer,
            group,
            layout,
        }
    }

    /// Makes the module of a shader writing `value` into a store.
    pub(super) fn writing(device: &dyn GraphicsDevice, value: u32) -> ShaderModuleId {
        let source = format!(
            "@group(0) @binding(0) var<storage, read_write> word: u32;
             @compute @workgroup_size(1) fn cs_main() {{ word = {value}u; }}"
        );
        module(device, source)
    }

    /// Returns the descriptor of a pipeline writing this store with `module`.
    pub(super) fn descriptor(&self, module: ShaderModuleId) -> ComputePipelineDescriptor<'static> {
        ComputePipelineDescriptor {
            label: Some(Cow::Borrowed("store")),
            layout: Some(self.layout),
            shader_module: module,
            entry_point: Cow::Borrowed("cs_main"),
        }
    }

    /// Dispatches `pipeline` once over this store and submits.
    pub(super) fn dispatch(&self, device: &dyn GraphicsDevice, pipeline: ComputePipelineId) {
        let mut encoder = device.create_command_encoder(Some("pipeline test dispatch"));
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some("pipeline test dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        device.submit_command_buffer(encoder.finish().expect("the encoder finishes"));
    }

    /// Dispatches `pipeline` and returns the word this store then holds.
    fn written(&self, gpu: &Gpu, pipeline: ComputePipelineId) -> u32 {
        self.dispatch(&gpu.device, pipeline);
        let stored = gpu
            .device
            .get_wgpu_buffer(self.buffer)
            .expect("the device holds the buffer");
        let device = gpu.device.wgpu_device();
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pipeline test readback"),
            size: WORD,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pipeline test readback"),
        });
        encoder.copy_buffer_to_buffer(&stored, 0, &readback, 0, WORD);
        gpu.device.wgpu_queue().submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device finishes the readback");
        receiver
            .recv()
            .expect("the map callback runs")
            .expect("the readback maps");
        let bytes = readback.slice(..).get_mapped_range();
        u32::from_le_bytes(bytes[..].try_into().expect("one word is read"))
    }
}

/// Returns how many render and compute pipelines the device holds.
fn pipelines_held(gpu: &Gpu) -> (usize, usize) {
    gpu.device
        .with_registry(|r| (r.pipelines.len(), r.compute_pipelines.len()))
        .expect("the registry is readable")
}

/// Asserts that `result` refuses the pipeline `label` as failing to compile,
/// for want of `entry_point`.
fn assert_lacks<T: Debug>(result: Result<T, ResourceError>, label: &str, entry_point: &str) {
    match result {
        Err(ResourceError::Pipeline(PipelineError::CompilationFailed {
            label: named,
            details,
        })) => {
            assert_eq!(named.as_deref(), Some(label));
            assert!(details.contains(entry_point), "says why: {details}");
        }
        other => panic!("`{label}` without `{entry_point}`: {other:?}"),
    }
}

/// A replaced render pipeline draws with the new shader under the id it had.
#[test]
fn a_replaced_render_pipeline_draws_the_new_shader_under_its_id() {
    let Some(gpu) = Gpu::new("a_replaced_render_pipeline_draws_the_new_shader_under_its_id") else {
        return;
    };
    let device = &gpu.device;
    let id = device
        .create_render_pipeline(&paint_descriptor(painting(device, RED)))
        .expect("the device builds the pipeline");
    assert_eq!(drawn(&gpu, id), [RED]);

    device
        .replace_render_pipeline(id, &paint_descriptor(painting(device, GREEN)))
        .expect("the device replaces the pipeline");

    assert_eq!(drawn(&gpu, id), [GREEN]);
    assert_eq!(pipelines_held(&gpu), (1, 0), "the replaced one is let go");
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A replaced compute pipeline dispatches the new shader under the id it had.
#[test]
fn a_replaced_compute_pipeline_dispatches_the_new_shader_under_its_id() {
    let test = "a_replaced_compute_pipeline_dispatches_the_new_shader_under_its_id";
    let Some(gpu) = Gpu::new(test) else {
        return;
    };
    let device = &gpu.device;
    let store = Store::new(device);
    let id = device
        .create_compute_pipeline(&store.descriptor(Store::writing(device, 1)))
        .expect("the device builds the pipeline");
    assert_eq!(store.written(&gpu, id), 1);

    device
        .replace_compute_pipeline(id, &store.descriptor(Store::writing(device, 2)))
        .expect("the device replaces the pipeline");

    assert_eq!(store.written(&gpu, id), 2);
    assert_eq!(pipelines_held(&gpu), (0, 1), "the replaced one is let go");
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A pass being recorded keeps the pipeline it was given when that one is
/// replaced, and is given the new one when it asks again.
#[test]
fn a_pass_being_recorded_keeps_the_pipeline_replaced_meanwhile() {
    let Some(gpu) = Gpu::new("a_pass_being_recorded_keeps_the_pipeline_replaced_meanwhile") else {
        return;
    };
    let device = &gpu.device;
    let id = device
        .create_render_pipeline(&paint_descriptor(painting(device, RED)))
        .expect("the device builds the pipeline");
    let green = paint_descriptor(painting(device, GREEN));
    let (texture, view) = target(&gpu);

    let colors = [cleared(&view)];
    let mut encoder = device.create_command_encoder(Some("replaced meanwhile"));
    {
        let mut pass = encoder
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("replaced meanwhile"),
                color_attachments: &colors,
                depth_stencil_attachment: None,
            })
            .expect("the pass is begun");
        pass.set_pipeline(&id);
        device
            .replace_render_pipeline(id, &green)
            .expect("the device replaces the pipeline");
        pass.set_scissor_rect(0, 0, SIDE / 2, SIDE);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&id);
        pass.set_scissor_rect(SIDE / 2, 0, SIDE / 2, SIDE);
        pass.draw(0..3, 0..1);
    }
    device.submit_command_buffer(encoder.finish().expect("the encoder finishes"));

    let row = [[RED; SIDE as usize / 2], [GREEN; SIDE as usize / 2]].concat();
    assert_eq!(gpu.read(texture), row.repeat(SIDE as usize));
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// Replacing an id that names no live pipeline, never made or destroyed since,
/// is refused, and registers nothing.
#[test]
fn replacing_an_id_that_names_no_pipeline_is_refused() {
    let Some(gpu) = Gpu::new("replacing_an_id_that_names_no_pipeline_is_refused") else {
        return;
    };
    let device = &gpu.device;
    let store = Store::new(device);
    let paint = paint_descriptor(painting(device, RED));
    let write = store.descriptor(Store::writing(device, 1));
    let render = device
        .create_render_pipeline(&paint)
        .expect("the device builds the render pipeline");
    device
        .destroy_render_pipeline(render)
        .expect("the device destroys the render pipeline");
    let compute = device
        .create_compute_pipeline(&write)
        .expect("the device builds the compute pipeline");
    device
        .destroy_compute_pipeline(compute)
        .expect("the device destroys the compute pipeline");

    for id in [render, RenderPipelineId(usize::MAX)] {
        let replaced = device.replace_render_pipeline(id, &paint);
        assert!(replaced.is_err(), "{id:?} names no pipeline");
    }
    for id in [compute, ComputePipelineId(u64::MAX)] {
        let replaced = device.replace_compute_pipeline(id, &write);
        assert!(replaced.is_err(), "{id:?} names no pipeline");
    }

    assert_eq!(pipelines_held(&gpu), (0, 0), "nothing is registered");
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// Returns descriptors whose vertex, then fragment, shader has no such entry
/// point, each with the entry point it lacks.
fn paint_descriptors_lacking_an_entry(
    device: &dyn GraphicsDevice,
) -> [(RenderPipelineDescriptor<'static>, &'static str); 2] {
    let whole = painting(device, GREEN);
    let unfinished = unfinished(device);
    [
        (paint_descriptor(unfinished), "vs_main"),
        (
            RenderPipelineDescriptor {
                fragment_shader_module: Some(unfinished),
                ..paint_descriptor(whole)
            },
            "fs_main",
        ),
    ]
}

/// A pipeline whose shader has no such entry point is refused, saying so: no id
/// is handed out, and wgpu's refusal does not reach the uncaptured handler.
#[test]
fn creating_a_pipeline_whose_shader_lacks_its_entry_point_is_refused() {
    let test = "creating_a_pipeline_whose_shader_lacks_its_entry_point_is_refused";
    let Some(gpu) = Gpu::new(test) else {
        return;
    };
    let device = &gpu.device;
    let store = Store::new(device);

    for (descriptor, entry_point) in paint_descriptors_lacking_an_entry(device) {
        let created = device.create_render_pipeline(&descriptor);
        assert_lacks(created, "paint", entry_point);
    }
    let created = device.create_compute_pipeline(&store.descriptor(unfinished(device)));
    assert_lacks(created, "store", "cs_main");

    assert_eq!(pipelines_held(&gpu), (0, 0), "nothing is registered");
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A render pipeline whose replacement is refused still draws under its id.
///
/// It is refused when its shader lacks the entry point, vertex or fragment, or
/// is no module of the device; nothing reaches the uncaptured handler.
#[test]
fn a_render_pipeline_whose_replacement_is_refused_still_draws() {
    let Some(gpu) = Gpu::new("a_render_pipeline_whose_replacement_is_refused_still_draws") else {
        return;
    };
    let device = &gpu.device;
    let id = device
        .create_render_pipeline(&paint_descriptor(painting(device, RED)))
        .expect("the device builds the pipeline");

    for (descriptor, entry_point) in paint_descriptors_lacking_an_entry(device) {
        let replaced = device.replace_render_pipeline(id, &descriptor);
        assert_lacks(replaced, "paint", entry_point);
        assert_eq!(drawn(&gpu, id), [RED], "without `{entry_point}`");
    }
    let no_module = paint_descriptor(ShaderModuleId(usize::MAX));
    let replaced = device.replace_render_pipeline(id, &no_module);
    assert!(replaced.is_err(), "no module: {replaced:?}");
    assert_eq!(drawn(&gpu, id), [RED], "without its module");

    assert_eq!(pipelines_held(&gpu), (1, 0));
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A compute pipeline whose replacement is refused still dispatches under its id.
///
/// It is refused when its shader lacks the entry point, or is no module of the
/// device; nothing reaches the uncaptured handler.
#[test]
fn a_compute_pipeline_whose_replacement_is_refused_still_dispatches() {
    let test = "a_compute_pipeline_whose_replacement_is_refused_still_dispatches";
    let Some(gpu) = Gpu::new(test) else {
        return;
    };
    let device = &gpu.device;
    let store = Store::new(device);
    let id = device
        .create_compute_pipeline(&store.descriptor(Store::writing(device, 7)))
        .expect("the device builds the pipeline");

    let replaced = device.replace_compute_pipeline(id, &store.descriptor(unfinished(device)));
    assert_lacks(replaced, "store", "cs_main");
    let no_module = store.descriptor(ShaderModuleId(usize::MAX));
    let replaced = device.replace_compute_pipeline(id, &no_module);
    assert!(replaced.is_err(), "no module: {replaced:?}");

    assert_eq!(store.written(&gpu, id), 7);
    assert_eq!(pipelines_held(&gpu), (0, 1));
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A shader edited while a lane keeps its pipeline's id is drawn under that id.
///
/// An edit read while it is being written, with no entry point yet, leaves the
/// last pipeline drawing, and wgpu reports nothing.
#[test]
fn an_edited_shader_is_drawn_under_the_id_its_lane_keeps() {
    let Some(gpu) = Gpu::new("an_edited_shader_is_drawn_under_the_id_its_lane_keeps") else {
        return;
    };
    let device = &gpu.device;
    let shader = "khora::pipelines::grid";
    let system = WgpuPipelineSystem::new().expect("the pipeline system composes");
    let edit = |source: String| {
        system.set_overlay_source(shader, source);
        system
            .recompose_dirty(device)
            .expect("a rebuild that fails is logged, not returned");
    };
    edit(paint_source(RED));
    let id = system
        .pipeline(
            device,
            &PipelineSpec {
                label: "edited",
                shader,
                variant: ShaderVariantKey::empty(),
                bind_group_layouts: Vec::new(),
                vertex_buffers: Vec::new(),
                vs_entry: "vs_main",
                fs_entry: Some("fs_main"),
                primitive: PrimitiveStateDescriptor::default(),
                depth_stencil: None,
                color_targets: vec![rgba8_target()],
                multisample: one_sample(),
            },
        )
        .expect("the pipeline is served");
    assert_eq!(drawn(&gpu, id), [RED]);

    edit(paint_source(GREEN));
    assert_eq!(drawn(&gpu, id), [GREEN], "after the edit");

    edit(unfinished_source());
    assert_eq!(drawn(&gpu, id), [GREEN], "while it is being written");

    edit(paint_source(RED));
    assert_eq!(drawn(&gpu, id), [RED], "once it is written");
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}

/// A pipeline first asked for while a lib its shader imports names a binding
/// its layout has not is refused, and is built once that lib is mended.
#[test]
fn a_pipeline_refused_for_a_lib_is_built_once_the_lib_is_mended() {
    let Some(gpu) = Gpu::new("a_pipeline_refused_for_a_lib_is_built_once_the_lib_is_mended") else {
        return;
    };
    let device = &gpu.device;
    let system = WgpuPipelineSystem::new().expect("the pipeline system composes");
    let edit = |module: &str, source: String| {
        system.set_overlay_source(module, source);
        system
            .recompose_dirty(device)
            .expect("a rebuild that fails is logged, not returned");
    };
    let camera_at = |binding: u32| {
        format!(
            "#define_import_path khora::std::camera
             struct Camera {{ shift: vec4<f32> }}
             @group(0) @binding({binding}) var<uniform> camera: Camera;"
        )
    };
    let through_camera = "#import khora::std::camera::camera
         @vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
             let corner = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
             return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0) + camera.shift;
         }
         @fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";
    let shader = "khora::pipelines::grid";
    let spec = PipelineSpec {
        label: "through the camera",
        shader,
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![LayoutSpec::Named(LayoutKey::Camera)],
        vertex_buffers: Vec::new(),
        vs_entry: "vs_main",
        fs_entry: Some("fs_main"),
        primitive: PrimitiveStateDescriptor::default(),
        depth_stencil: None,
        color_targets: vec![rgba8_target()],
        multisample: one_sample(),
    };
    edit(shader, through_camera.to_owned());

    edit("khora::std::camera", camera_at(7));
    let refused = system.pipeline(device, &spec);
    assert!(refused.is_err(), "the camera's layout has no binding 7");

    edit("khora::std::camera", camera_at(0));
    let built = system.pipeline(device, &spec);

    assert!(built.is_ok(), "once the lib is mended: {built:?}");
    assert_eq!(gpu.reported_errors(), Vec::<String>::new());
}
