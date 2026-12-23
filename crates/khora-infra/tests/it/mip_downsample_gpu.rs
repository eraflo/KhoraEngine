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

//! `khora::pipelines::mip_downsample` drawn on a real adapter: a colour level
//! is filtered in linear light, a data level on its raw values, an odd axis by
//! the three weighted taps of an exact box, and a normal map's level stays
//! unit length.
//!
//! The shader is composed by the engine's own `WgpuPipelineSystem` under its
//! logical name, and the WGSL it hands the device is caught by a recording
//! `GraphicsDevice`, then built as a render pipeline on a real wgpu device
//! (any adapter, the software fallback included). Each test writes level 0 of
//! a small texture, draws level 1 from it with one full-screen triangle that
//! reads level 0 alone, bound at group 0, binding 0, and reads level 1 back.
//! The shader is composed before any adapter is asked for; without an adapter
//! each test then returns.

use std::borrow::Cow;
use std::sync::{mpsc, Mutex, MutexGuard};

use khora_core::math::Vec3;
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutId, BindingType, CommandBufferId, TextureSampleType, TextureViewDimension,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::state::ColorWrites;
use khora_core::renderer::api::pipeline::{
    ColorTargetStateDescriptor, ComputePipelineDescriptor, ComputePipelineId, LayoutSpec,
    MultisampleStateDescriptor, PipelineLayoutDescriptor, PipelineLayoutId, PipelineSpec,
    PrimitiveStateDescriptor, RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, SampleCount, SamplerDescriptor, SamplerId, TextureDescriptor,
    TextureFormat, TextureId, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{
    ShaderModuleDescriptor, ShaderModuleId, ShaderSourceData, ShaderVariantKey,
};
use khora_core::renderer::api::util::ShaderStageFlags;
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::{CommandEncoder, GraphicsDevice, PipelineSystem};
use khora_infra::graphics::WgpuPipelineSystem;

/// The downsample shader's logical name.
const MIP_DOWNSAMPLE: &str = "khora::pipelines::mip_downsample";
/// The entry drawing a colour or data level.
const COLOUR_ENTRY: &str = "fs_mip";
/// The entry drawing a normal map's level, renormalised.
const NORMAL_ENTRY: &str = "fs_mip_normal";
/// A copy's rows are laid out at a multiple of this many bytes.
const ROW_ALIGNMENT: u32 = 256;

/// An opaque black texel.
const BLACK: [u8; 4] = [0, 0, 0, 255];
/// An opaque white texel.
const WHITE: [u8; 4] = [255, 255, 255, 255];

// ─── The shader, composed by the engine ─────────────────────────────────────

/// A `GraphicsDevice` that keeps the WGSL the `PipelineSystem` composes and
/// the fragment entry of each render pipeline it is asked for, and builds
/// nothing: the module is compiled on the real device afterwards.
#[derive(Debug, Default)]
struct ComposedWgsl {
    source: Mutex<Option<String>>,
    fragment_entries: Mutex<Vec<String>>,
}

impl GraphicsDevice for ComposedWgsl {
    fn create_shader_module(
        &self,
        d: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        let ShaderSourceData::Wgsl(source) = &d.source;
        *self.source.lock().expect("the composed-source lock") = Some(source.to_string());
        Ok(ShaderModuleId(0))
    }
    fn destroy_shader_module(&self, _id: ShaderModuleId) -> Result<(), ResourceError> {
        unreachable!("the shader is composed, never destroyed")
    }
    fn create_render_pipeline(
        &self,
        d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        let mut entries = self
            .fragment_entries
            .lock()
            .expect("the fragment-entries lock");
        entries.push(d.fragment_entry_point.as_deref().unwrap_or("").to_owned());
        Ok(RenderPipelineId(entries.len()))
    }
    fn replace_render_pipeline(
        &self,
        _id: RenderPipelineId,
        d: &RenderPipelineDescriptor,
    ) -> Result<(), ResourceError> {
        self.fragment_entries
            .lock()
            .expect("the fragment-entries lock")
            .push(d.fragment_entry_point.as_deref().unwrap_or("").to_owned());
        Ok(())
    }
    fn create_pipeline_layout(
        &self,
        _d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        Ok(PipelineLayoutId(0))
    }
    fn destroy_render_pipeline(&self, _id: RenderPipelineId) -> Result<(), ResourceError> {
        unreachable!("the pipeline is composed, never destroyed")
    }
    fn create_compute_pipeline(
        &self,
        _d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        unreachable!("the downsample is a render pipeline")
    }
    fn replace_compute_pipeline(
        &self,
        _id: ComputePipelineId,
        _d: &ComputePipelineDescriptor,
    ) -> Result<(), ResourceError> {
        unreachable!("the downsample is a render pipeline")
    }
    fn destroy_compute_pipeline(&self, _id: ComputePipelineId) -> Result<(), ResourceError> {
        unreachable!("the downsample is a render pipeline")
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        Ok(BindGroupLayoutId(0))
    }
    fn create_bind_group(&self, _d: &BindGroupDescriptor) -> Result<BindGroupId, ResourceError> {
        unreachable!("composing binds nothing")
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        unreachable!("composing destroys nothing")
    }
    fn destroy_bind_group(&self, _id: BindGroupId) -> Result<(), ResourceError> {
        unreachable!("composing binds nothing")
    }
    fn create_buffer(&self, _d: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        unreachable!("composing makes no buffer")
    }
    fn create_buffer_with_data(
        &self,
        _d: &BufferDescriptor,
        _data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        unreachable!("composing makes no buffer")
    }
    fn destroy_buffer(&self, _id: BufferId) -> Result<(), ResourceError> {
        unreachable!("composing makes no buffer")
    }
    fn write_buffer(&self, _id: BufferId, _offset: u64, _data: &[u8]) -> Result<(), ResourceError> {
        unreachable!("composing makes no buffer")
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        unreachable!("composing makes no buffer")
    }
    fn create_texture(&self, _d: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        unreachable!("composing makes no texture")
    }
    fn destroy_texture(&self, _id: TextureId) -> Result<(), ResourceError> {
        unreachable!("composing makes no texture")
    }
    fn write_texture(
        &self,
        _id: TextureId,
        _data: &[u8],
        _bytes_per_row: Option<u32>,
        _offset: khora_core::math::dimension::Origin3D,
        _size: khora_core::math::dimension::Extent3D,
    ) -> Result<(), ResourceError> {
        unreachable!("composing makes no texture")
    }
    fn create_texture_view(
        &self,
        _id: TextureId,
        _d: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        unreachable!("composing makes no texture")
    }
    fn destroy_texture_view(&self, _id: TextureViewId) -> Result<(), ResourceError> {
        unreachable!("composing makes no texture")
    }
    fn create_sampler(&self, _d: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        unreachable!("composing makes no sampler")
    }
    fn destroy_sampler(&self, _id: SamplerId) -> Result<(), ResourceError> {
        unreachable!("composing makes no sampler")
    }
    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        unreachable!("composing records no command")
    }
    fn submit_command_buffer(&self, _command_buffer: CommandBufferId) {
        unreachable!("composing records no command")
    }
    fn get_surface_format(&self) -> Option<TextureFormat> {
        None
    }
    fn get_surface_size(&self) -> (u32, u32) {
        (0, 0)
    }
    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        unreachable!("composing reads no adapter")
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        false
    }
}

/// The source level's binding: one unfiltered 2D float texture, read by the fragment stage.
fn source_entry() -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStageFlags::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    }
}

/// The downsample pipeline drawing with `entry` into `format`, as a texture's mip chain asks for it.
fn downsample_spec(entry: &'static str, format: TextureFormat) -> PipelineSpec {
    PipelineSpec {
        label: "mip downsample test",
        shader: MIP_DOWNSAMPLE,
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![LayoutSpec::Inline {
            label: "mip downsample test source",
            entries: Cow::Owned(vec![source_entry()]),
        }],
        vertex_buffers: Vec::new(),
        vs_entry: "vs_main",
        fs_entry: Some(entry),
        primitive: PrimitiveStateDescriptor::default(),
        depth_stencil: None,
        color_targets: vec![ColorTargetStateDescriptor {
            format,
            blend: None,
            write_mask: ColorWrites::ALL,
        }],
        multisample: MultisampleStateDescriptor {
            count: SampleCount::X1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
    }
}

/// The downsample shader as the engine composes it for `entry` drawing into
/// `format`, built through `PipelineSystem::pipeline` by its logical name.
fn composed_downsample(entry: &'static str, format: TextureFormat) -> String {
    let system = WgpuPipelineSystem::new().expect("the pipeline system registers its libs");
    let capture = ComposedWgsl::default();
    system
        .pipeline(&capture, &downsample_spec(entry, format))
        .unwrap_or_else(|e| panic!("`{MIP_DOWNSAMPLE}` does not compose for `{entry}`: {e:?}"));
    let source = capture
        .source
        .lock()
        .expect("the composed-source lock")
        .take();
    source.expect("composing the downsample hands its WGSL to the device")
}

// ─── Level 1, drawn on the GPU ──────────────────────────────────────────────

/// A wgpu device and queue, and the test's turn on the GPU — declared last,
/// so it is given back after the device is dropped.
struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    _turn: MutexGuard<'static, ()>,
}

/// A device on this machine's adapter, or `None` (logged) without any.
fn gpu(test: &str) -> Option<Gpu> {
    let turn = crate::gpu_test::exclusive_gpu();
    let Some(adapter) = crate::gpu_test::test_adapter() else {
        log::warn!("{test}: no wgpu adapter, skipped");
        return None;
    };
    match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some(test),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        experimental_features: wgpu::ExperimentalFeatures::default(),
        memory_hints: wgpu::MemoryHints::default(),
        trace: wgpu::Trace::Off,
    })) {
        Ok((device, queue)) => Some(Gpu {
            device,
            queue,
            _turn: turn,
        }),
        Err(e) => {
            log::warn!("{test}: no device ({e}), skipped");
            None
        }
    }
}

/// The wgpu twin of an engine texture format the tests draw into.
fn wgpu_format(format: TextureFormat) -> wgpu::TextureFormat {
    match format {
        TextureFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::Rgba8UnormSrgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        other => panic!("the tests draw into no {other:?} texture"),
    }
}

/// Draws level 1 of a `width` × `height` texture in `format`, whose level 0
/// holds `texels` row by row, with the downsample's `entry`; returns level
/// 1's texels row by row, or `None` without an adapter.
fn level_one(
    entry: &'static str,
    format: TextureFormat,
    width: u32,
    height: u32,
    texels: &[[u8; 4]],
) -> Option<Vec<[u8; 4]>> {
    assert_eq!(texels.len(), (width * height) as usize, "a texel per pixel");
    let wgsl = composed_downsample(entry, format);
    let gpu = gpu(entry)?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let format = wgpu_format(format);
    let (out_width, out_height) = ((width >> 1).max(1), (height >> 1).max(1));

    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(MIP_DOWNSAMPLE),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mip downsample source layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mip downsample pipeline layout"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mip downsample pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mip downsample texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 2,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let pixels: Vec<u8> = texels.iter().flatten().copied().collect();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let level = |base_mip_level: u32| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("mip downsample level"),
            base_mip_level,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    let (source, target) = (level(0), level(1));
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mip downsample source"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&source),
        }],
    });
    let padded_row = (4 * out_width).div_ceil(ROW_ALIGNMENT) * ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mip downsample readback"),
        size: u64::from(padded_row * out_height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mip downsample encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mip downsample level 1"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, Some(&bind_group), &[]);
        pass.draw(0..3, 0..1);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 1,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(out_height),
            },
        },
        wgpu::Extent3d {
            width: out_width,
            height: out_height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    if let Some(error) = pollster::block_on(scope.pop()) {
        panic!("drawing level 1 with `{entry}` fails validation: {error}");
    }

    let (sender, receiver) = mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the device finishes drawing level 1");
    receiver
        .recv()
        .expect("the map callback runs")
        .expect("the level 1 readback maps");
    let texels = {
        let bytes = readback.slice(..).get_mapped_range();
        (0..out_height)
            .flat_map(|row| {
                let start = (row * padded_row) as usize;
                bytes[start..start + (4 * out_width) as usize]
                    .as_chunks::<4>()
                    .0
                    .to_vec()
            })
            .collect()
    };
    readback.unmap();
    Some(texels)
}

/// Asserts each of `got`'s channels is within one step of `expected`'s.
fn assert_texel_near(got: [u8; 4], expected: [u8; 4], what: &str) {
    let near = got
        .iter()
        .zip(expected)
        .all(|(&got, expected)| got.abs_diff(expected) <= 1);
    assert!(near, "{what}: got {got:?}, expected {expected:?} ± 1");
}

/// A 2 × 2 black and white checker, row by row.
fn checker() -> [[u8; 4]; 4] {
    [BLACK, WHITE, WHITE, BLACK]
}

/// Encodes a unit normal as an 8-bit texel, `0.5 n + 0.5`, with opacity `alpha`.
fn encode_normal(normal: Vec3, alpha: u8) -> [u8; 4] {
    let channel = |value: f32| ((value * 0.5 + 0.5) * 255.0).round() as u8;
    [
        channel(normal.x),
        channel(normal.y),
        channel(normal.z),
        alpha,
    ]
}

/// Decodes an 8-bit texel's normal, `2 c - 1`.
fn decode_normal(texel: [u8; 4]) -> Vec3 {
    let channel = |value: u8| f32::from(value) / 255.0 * 2.0 - 1.0;
    Vec3::new(channel(texel[0]), channel(texel[1]), channel(texel[2]))
}

/// The weights of the exact box reading the odd axis of `2 n + 1` texels into
/// texel `i` of `n`: taps `2i`, `2i + 1` and `2i + 2`.
fn odd_box(n: u32, i: u32) -> [f32; 3] {
    let width = (2 * n + 1) as f32;
    [
        (n - i) as f32 / width,
        n as f32 / width,
        (i + 1) as f32 / width,
    ]
}

// ─── Behaviour ──────────────────────────────────────────────────────────────

/// **Mips of a colour texture are filtered in linear light.**
///
/// A 2 × 2 black and white checker in `Rgba8UnormSrgb`: the hardware decodes
/// level 0 to linear, the average is 0.5, and the sRGB target encodes it as
/// `1.055 · 0.5^(1/2.4) − 0.055` ≈ 0.735, so 188 — not the 128 an average of
/// the encoded values would give.
#[test]
fn mips_of_a_colour_texture_are_filtered_in_linear_light() {
    let Some(level) = level_one(
        COLOUR_ENTRY,
        TextureFormat::Rgba8UnormSrgb,
        2,
        2,
        &checker(),
    ) else {
        return;
    };

    assert_eq!(level.len(), 1, "level 1 of a 2 × 2 texture is one texel");
    assert_texel_near(level[0], [188, 188, 188, 255], "the checker's colour level");
}

/// **Mips of a data texture average the raw values.**
///
/// The same checker in `Rgba8Unorm`: no decoding, the average of 0 and 255 is
/// 127.5, so 128 ± 1.
#[test]
fn mips_of_a_data_texture_average_the_raw_values() {
    let Some(level) = level_one(COLOUR_ENTRY, TextureFormat::Rgba8Unorm, 2, 2, &checker()) else {
        return;
    };

    assert_eq!(level.len(), 1, "level 1 of a 2 × 2 texture is one texel");
    assert_texel_near(level[0], [128, 128, 128, 255], "the checker's data level");
}

/// **An odd axis is downsampled by three weighted taps.**
///
/// A 5 × 1 row halves to 2 texels. Each covers two and a half source texels,
/// so texel `i` reads `2i`, `2i + 1`, `2i + 2` weighted `(n − i)/(2n + 1)`,
/// `n/(2n + 1)`, `(i + 1)/(2n + 1)` with `n = 2`: `[0, 50, 100, 150, 250]`
/// gives 40 and 180, where two taps would give 25 and 125.
#[test]
fn an_odd_axis_is_downsampled_by_three_weighted_taps() {
    let row = [0u8, 50, 100, 150, 250];
    let texels: Vec<[u8; 4]> = row.iter().map(|&red| [red, 255 - red, 60, 255]).collect();

    let Some(level) = level_one(COLOUR_ENTRY, TextureFormat::Rgba8Unorm, 5, 1, &texels) else {
        return;
    };

    assert_eq!(level.len(), 2, "level 1 of a 5 × 1 row is 2 texels");
    for (i, got) in (0..2u32).zip(&level) {
        let taps = &texels[(2 * i) as usize..(2 * i + 3) as usize];
        let mut expected = [0u8; 4];
        for (channel, value) in expected.iter_mut().enumerate() {
            let sum: f32 = taps
                .iter()
                .zip(odd_box(2, i))
                .map(|(texel, weight)| f32::from(texel[channel]) * weight)
                .sum();
            *value = sum.round() as u8;
        }
        assert_texel_near(*got, expected, &format!("texel {i} of the odd row"));
    }
}

/// **Mips of a normal map stay unit length.**
///
/// Two unit normals, `(0.8, 0, 0.6)` and `(−0.6, 0, 0.8)`, side by side: the
/// normal entry decodes them, sums, renormalises and encodes, so the level
/// decodes to a unit vector along their bisector, each channel within one
/// step of it; the opacities are averaged. A plain average would decode to a
/// vector about 0.7 long.
#[test]
fn mips_of_a_normal_map_stay_unit_length() {
    let texels = [
        encode_normal(Vec3::new(0.8, 0.0, 0.6), 255),
        encode_normal(Vec3::new(-0.6, 0.0, 0.8), 101),
    ];

    let Some(level) = level_one(NORMAL_ENTRY, TextureFormat::Rgba8Unorm, 2, 1, &texels) else {
        return;
    };

    assert_eq!(level.len(), 1, "level 1 of a 2 × 1 texture is one texel");
    let bisector = (decode_normal(texels[0]) + decode_normal(texels[1])).normalize();
    assert_texel_near(
        level[0],
        encode_normal(bisector, 178),
        "the normal level: the bisector, the opacities averaged",
    );
    let length = decode_normal(level[0]).length();
    assert!(
        (length - 1.0).abs() <= 2.0 * 3f32.sqrt() / 255.0,
        "the normal level decodes to a unit vector, not {length}"
    );
}

/// **Each downsample entry is a pipeline of its own, in one format.**
///
/// A data map and a normal map are both `Rgba8Unorm`, and one pipeline system
/// serves every texture's chain: the normal map's levels must be drawn by
/// `fs_mip_normal` even once a data map's chain built `fs_mip` for the same
/// format, and the other way round, or one of them is filtered the wrong way.
#[test]
fn each_downsample_entry_is_a_pipeline_of_its_own_in_one_format() {
    let system = WgpuPipelineSystem::new().expect("the pipeline system registers its libs");
    let device = ComposedWgsl::default();

    let data = system
        .pipeline(
            &device,
            &downsample_spec(COLOUR_ENTRY, TextureFormat::Rgba8Unorm),
        )
        .expect("the data map's downsample is built");
    let normal = system
        .pipeline(
            &device,
            &downsample_spec(NORMAL_ENTRY, TextureFormat::Rgba8Unorm),
        )
        .expect("the normal map's downsample is built");

    let built = device
        .fragment_entries
        .lock()
        .expect("the fragment-entries lock")
        .clone();
    assert_eq!(
        built,
        vec![COLOUR_ENTRY.to_owned(), NORMAL_ENTRY.to_owned()],
        "the device is asked for a pipeline of each entry"
    );
    assert_ne!(
        data, normal,
        "the normal map is drawn by the data map's pipeline"
    );
}

/// **Both odd axes are downsampled by their weighted taps at once.**
///
/// A 5 × 3 texture halves to 2 × 1: texel `i` reads the 3 × 3 block from
/// column `2i`, row 0, each tap weighted by the product of its column's
/// weight on the 5-wide axis (`n = 2`) and its row's on the 3-high one
/// (`n = 1`, a third each). Every texel differs, so an axis read with the
/// other's size or weights shows.
#[test]
fn both_odd_axes_are_downsampled_by_their_weighted_taps() {
    let (width, height) = (5u32, 3u32);
    let texels: Vec<[u8; 4]> = (0..width * height)
        .map(|index| {
            let (x, y) = (index % width, index / width);
            [(x * 60) as u8, (y * 120) as u8, (index * 17) as u8, 255]
        })
        .collect();

    let Some(level) = level_one(
        COLOUR_ENTRY,
        TextureFormat::Rgba8Unorm,
        width,
        height,
        &texels,
    ) else {
        return;
    };

    assert_eq!(level.len(), 2, "level 1 of a 5 × 3 texture is 2 × 1 texels");
    for (i, got) in (0..2u32).zip(&level) {
        let columns = odd_box(2, i);
        let rows = odd_box(1, 0);
        let mut expected = [0u8; 4];
        for (channel, value) in expected.iter_mut().enumerate() {
            let mut sum = 0.0f32;
            for (row, row_weight) in rows.iter().enumerate() {
                for (column, column_weight) in columns.iter().enumerate() {
                    let index = row as u32 * width + 2 * i + column as u32;
                    let texel = texels[index as usize];
                    sum += f32::from(texel[channel]) * row_weight * column_weight;
                }
            }
            *value = sum.round() as u8;
        }
        assert_texel_near(*got, expected, &format!("texel {i} of the 5 × 3 level"));
    }
}
