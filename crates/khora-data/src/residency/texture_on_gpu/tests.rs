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

//! The texture residency's copies: one upload for the linear form, a view of
//! it for the sRGB form (an upload of its own, depending on nothing, on a
//! device that cannot view a texture in another format), what each gives
//! back, and what a make the device refuses leaves behind.

use khora_core::gpu::DeviceCaps;
use std::sync::Arc;

use khora_core::math::{Extent3D, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutId, CommandBufferId,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, PipelineLayoutDescriptor, PipelineLayoutId,
    RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, CpuTexture, SampleCount, SamplerDescriptor, SamplerId,
    TextureDescriptor, TextureDimension, TextureFormat, TextureId, TextureUsage,
    TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::CommandEncoder;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{Form, Residency};
use khora_core::Runtime;

use super::{GpuTexture, TextureForm, TextureOnGpu};
use crate::gpu::tests::device::RecordingDevice;

/// A decoded 8-bit RGBA texture of `width` × 1, as the image decoder hands it over.
fn rgba8_texture(width: u32) -> CpuTexture {
    texture_in(TextureFormat::Rgba8Unorm, width)
}

/// A decoded texture of `width` × 1 in `format`.
fn texture_in(format: TextureFormat, width: u32) -> CpuTexture {
    CpuTexture {
        pixels: vec![255; (width * format.bytes_per_pixel()) as usize],
        size: Extent3D {
            width,
            height: 1,
            depth_or_array_layers: 1,
        },
        format,
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        usage: TextureUsage::COPY_DST | TextureUsage::TEXTURE_BINDING,
    }
}

/// Makes the linear form of a 2 × 1 texture on `device`.
fn linear_copy(device: &RecordingDevice) -> GpuTexture {
    let mut target: &dyn GraphicsDevice = device;
    TextureOnGpu::make(&rgba8_texture(2), TextureForm::Linear, &mut target)
        .expect("the device makes the linear form")
}

/// Derives the sRGB form from `base`, its linear form's copy, on `device`.
fn srgb_copy(
    base: &GpuTexture,
    device: &dyn GraphicsDevice,
) -> Result<GpuTexture, khora_core::residency::ResidencyError> {
    let mut target: &dyn GraphicsDevice = device;
    TextureOnGpu::derive(base, TextureForm::Srgb, &mut target)
}

/// Makes the sRGB form of `source` as a copy of its own, on `device`.
fn own_srgb_copy(source: &CpuTexture, device: &RecordingDevice) -> GpuTexture {
    let mut target: &dyn GraphicsDevice = device;
    TextureOnGpu::make(source, TextureForm::Srgb, &mut target)
        .expect("the device makes the sRGB upload")
}

/// A runtime whose graphics device is `device`.
fn runtime_on(device: RecordingDevice) -> Runtime {
    let mut runtime = Runtime::default();
    runtime
        .backends
        .insert(Arc::new(device) as Arc<dyn GraphicsDevice>);
    runtime
}

/// What a [`Refusing`] device refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// Every texture write.
    Writes,
    /// Every texture view.
    Views,
}

/// A recording device that refuses one kind of texture call; the rest it records.
#[derive(Debug)]
struct Refusing {
    inner: RecordingDevice,
    refused: Refused,
}

impl Refusing {
    /// A device refusing `refused`.
    fn new(refused: Refused) -> Self {
        Self {
            inner: RecordingDevice::default(),
            refused,
        }
    }

    /// The refusal the device answers with.
    fn refusal() -> ResourceError {
        ResourceError::BackendError("refused".into())
    }
}

impl GraphicsDevice for Refusing {
    fn create_shader_module(
        &self,
        _d: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        unreachable!("a texture compiles no shader")
    }
    fn destroy_shader_module(&self, _id: ShaderModuleId) -> Result<(), ResourceError> {
        unreachable!("a texture compiles no shader")
    }
    fn create_render_pipeline(
        &self,
        _d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        unreachable!("a texture builds no pipeline")
    }
    fn create_pipeline_layout(
        &self,
        _d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        unreachable!("a texture builds no pipeline")
    }
    fn destroy_render_pipeline(&self, _id: RenderPipelineId) -> Result<(), ResourceError> {
        unreachable!("a texture builds no pipeline")
    }
    fn create_compute_pipeline(
        &self,
        _d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        unreachable!("a texture builds no pipeline")
    }
    fn destroy_compute_pipeline(&self, _id: ComputePipelineId) -> Result<(), ResourceError> {
        unreachable!("a texture builds no pipeline")
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        unreachable!("a texture binds nothing")
    }
    fn create_bind_group(&self, _d: &BindGroupDescriptor) -> Result<BindGroupId, ResourceError> {
        unreachable!("a texture binds nothing")
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        unreachable!("a texture binds nothing")
    }
    fn destroy_bind_group(&self, _id: BindGroupId) -> Result<(), ResourceError> {
        unreachable!("a texture binds nothing")
    }
    fn create_buffer(&self, _d: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        unreachable!("a texture makes no buffer")
    }
    fn create_buffer_with_data(
        &self,
        _d: &BufferDescriptor,
        _data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        unreachable!("a texture makes no buffer")
    }
    fn destroy_buffer(&self, _id: BufferId) -> Result<(), ResourceError> {
        unreachable!("a texture makes no buffer")
    }
    fn write_buffer(&self, _id: BufferId, _offset: u64, _data: &[u8]) -> Result<(), ResourceError> {
        unreachable!("a texture makes no buffer")
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        unreachable!("a texture makes no buffer")
    }
    fn create_texture(&self, d: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        self.inner.create_texture(d)
    }
    fn destroy_texture(&self, id: TextureId) -> Result<(), ResourceError> {
        self.inner.destroy_texture(id)
    }
    fn write_texture(
        &self,
        id: TextureId,
        data: &[u8],
        bytes_per_row: Option<u32>,
        offset: Origin3D,
        size: Extent3D,
    ) -> Result<(), ResourceError> {
        if self.refused == Refused::Writes {
            return Err(Self::refusal());
        }
        self.inner
            .write_texture(id, data, bytes_per_row, offset, size)
    }
    fn create_texture_view(
        &self,
        texture: TextureId,
        d: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        if self.refused == Refused::Views {
            return Err(Self::refusal());
        }
        self.inner.create_texture_view(texture, d)
    }
    fn destroy_texture_view(&self, id: TextureViewId) -> Result<(), ResourceError> {
        self.inner.destroy_texture_view(id)
    }
    fn create_sampler(&self, _d: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        unreachable!("a texture makes no sampler")
    }
    fn destroy_sampler(&self, _id: SamplerId) -> Result<(), ResourceError> {
        unreachable!("a texture makes no sampler")
    }
    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        unreachable!("a texture records no command")
    }
    fn submit_command_buffer(&self, _command_buffer: CommandBufferId) {
        unreachable!("a texture records no command")
    }
    fn get_surface_format(&self) -> Option<TextureFormat> {
        None
    }
    fn get_surface_size(&self) -> (u32, u32) {
        (0, 0)
    }
    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        unreachable!("a texture reads no adapter")
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        false
    }
    fn caps(&self) -> DeviceCaps {
        self.inner.caps()
    }
}

/// **The linear form is the base form, and on a device with view formats the sRGB form is derived from it.**
#[test]
fn the_srgb_form_derives_from_the_linear_form_the_base() {
    let runtime = runtime_on(RecordingDevice::default());

    assert_eq!(TextureForm::BASE, TextureForm::Linear);
    assert_eq!(TextureForm::Linear.label(), "", "the base form's label");
    assert_ne!(
        TextureForm::Srgb.label(),
        "",
        "the sRGB form is a copy of its own"
    );
    assert_eq!(
        TextureOnGpu::derives(TextureForm::Srgb, &runtime),
        Some(TextureForm::Linear),
        "the sRGB form is made from the linear form's copy"
    );
    assert_eq!(
        TextureOnGpu::derives(TextureForm::Linear, &runtime),
        None,
        "the linear form is made from the decoded texture"
    );
}

/// **Without view formats, or without a device, the sRGB form derives from nothing.**
///
/// It is then made from the decoded texture, as a copy of its own.
#[test]
fn the_srgb_form_derives_from_nothing_without_view_formats_or_a_device() {
    let without_view_formats = runtime_on(RecordingDevice::without_view_formats());
    let without_device = Runtime::default();

    for (runtime, case) in [
        (&without_view_formats, "a device without view formats"),
        (&without_device, "no device"),
    ] {
        assert_eq!(
            TextureOnGpu::derives(TextureForm::Srgb, runtime),
            None,
            "{case}: the sRGB form is a copy of its own"
        );
        assert_eq!(
            TextureOnGpu::derives(TextureForm::Linear, runtime),
            None,
            "{case}: the linear form is made from the decoded texture"
        );
    }
}

/// **The linear form is one upload whose views may read it as sRGB.**
///
/// On a device with view formats, the texture is made once, in the linear
/// format, with the sRGB format among its view formats; the copy owns it, and
/// its view reads it linear.
#[test]
fn the_linear_form_is_one_upload_its_views_may_read_as_srgb() {
    let device = RecordingDevice::default();

    let copy = linear_copy(&device);

    let textures = device.textures();
    assert_eq!(textures.len(), 1, "one upload: {textures:?}");
    assert_eq!(copy.texture, textures[0].id, "the copy holds the upload");
    assert_eq!(
        textures[0].format,
        TextureFormat::Rgba8Unorm,
        "uploaded linear"
    );
    assert!(
        textures[0]
            .view_formats
            .contains(&TextureFormat::Rgba8UnormSrgb),
        "an sRGB view of it may be made: {:?}",
        textures[0].view_formats
    );
    assert!(copy.owns_texture, "the linear form owns its texture");
    assert_eq!(
        copy.format,
        TextureFormat::Rgba8Unorm,
        "the copy records its upload's format"
    );
    let view = device.view(copy.view).expect("the copy's view was made");
    assert_eq!(view.texture, copy.texture, "the view is of the upload");
    assert_ne!(
        view.format,
        Some(TextureFormat::Rgba8UnormSrgb),
        "the linear form's view reads the texture linear"
    );
}

/// **The sRGB form is a view of its base form's texture, owning no texture.**
#[test]
fn the_srgb_form_is_a_view_of_its_base_texture_owning_none() {
    let device = RecordingDevice::default();
    let base = linear_copy(&device);

    let srgb = srgb_copy(&base, &device).expect("the device makes the sRGB view");

    assert_eq!(device.textures().len(), 1, "nothing is uploaded again");
    assert_eq!(
        srgb.texture, base.texture,
        "the view is of the base form's texture"
    );
    assert!(!srgb.owns_texture, "the sRGB form owns no texture");
    assert_ne!(srgb.view, base.view, "a view of its own");
    let view = device.view(srgb.view).expect("the sRGB view was made");
    assert_eq!(view.texture, base.texture);
    assert_eq!(
        view.format,
        Some(TextureFormat::Rgba8UnormSrgb),
        "the view reads the texture as sRGB"
    );
}

/// **Releasing the sRGB form gives back its view only.**
///
/// The texture is the linear form's, which may still be bound.
#[test]
fn releasing_the_srgb_form_gives_back_its_view_only() {
    let device = RecordingDevice::default();
    let base = linear_copy(&device);
    let srgb = srgb_copy(&base, &device).expect("the device makes the sRGB view");
    let mut target: &dyn GraphicsDevice = &device;

    TextureOnGpu::release(&srgb, &mut target);

    assert_eq!(device.destroyed_views(), vec![srgb.view]);
    assert!(
        device.destroyed_textures().is_empty(),
        "the base form's texture is not given back with a view of it"
    );
}

/// **Releasing the linear form gives back its view and its texture.**
#[test]
fn releasing_the_linear_form_gives_back_its_view_and_its_texture() {
    let device = RecordingDevice::default();
    let base = linear_copy(&device);
    let mut target: &dyn GraphicsDevice = &device;

    TextureOnGpu::release(&base, &mut target);

    assert_eq!(device.destroyed_views(), vec![base.view]);
    assert_eq!(device.destroyed_textures(), vec![base.texture]);
}

/// **A texture whose pixels the device refuses gives its upload back.**
///
/// The make is all or nothing: a refused copy is asked again on the next
/// run, and an upload kept on each refusal would pile up on the device.
#[test]
fn a_texture_whose_pixels_are_refused_gives_its_upload_back() {
    let device = Refusing::new(Refused::Writes);
    let mut target: &dyn GraphicsDevice = &device;

    let made = TextureOnGpu::make(&rgba8_texture(2), TextureForm::Linear, &mut target);

    assert!(made.is_err(), "the refused write refuses the copy");
    let uploads: Vec<TextureId> = device.inner.textures().iter().map(|t| t.id).collect();
    assert_eq!(uploads.len(), 1, "the premise: the texture was made");
    assert_eq!(
        device.inner.destroyed_textures(),
        uploads,
        "the upload is given back"
    );
}

/// **A texture whose view the device refuses gives its upload back.**
#[test]
fn a_texture_whose_view_is_refused_gives_its_upload_back() {
    let device = Refusing::new(Refused::Views);
    let mut target: &dyn GraphicsDevice = &device;

    let made = TextureOnGpu::make(&rgba8_texture(2), TextureForm::Linear, &mut target);

    assert!(made.is_err(), "the refused view refuses the copy");
    let uploads: Vec<TextureId> = device.inner.textures().iter().map(|t| t.id).collect();
    assert_eq!(uploads.len(), 1, "the premise: the texture was made");
    assert_eq!(
        device.inner.destroyed_textures(),
        uploads,
        "the upload is given back"
    );
}

/// **A refused sRGB view leaves its base form's texture alone.**
///
/// The texture is the linear form's, still held and bound.
#[test]
fn a_refused_srgb_view_leaves_its_base_texture_alone() {
    let base = linear_copy(&RecordingDevice::default());
    let device = Refusing::new(Refused::Views);

    let derived = srgb_copy(&base, &device);

    assert!(derived.is_err(), "the refused view refuses the sRGB form");
    assert!(
        device.inner.destroyed().is_empty(),
        "nothing is given back: {:?}",
        device.inner.destroyed()
    );
}

// --- A device without view formats ----------------------------------------

/// **On a device without view formats, the linear upload asks for none.**
///
/// Such a device (an OpenGL or WebGL backend) refuses a texture asking to be
/// viewed in another format than its own.
#[test]
fn on_a_device_without_view_formats_the_linear_upload_asks_for_none() {
    let device = RecordingDevice::without_view_formats();

    let copy = linear_copy(&device);

    let textures = device.textures();
    assert_eq!(textures.len(), 1, "one upload: {textures:?}");
    assert_eq!(copy.texture, textures[0].id, "the copy holds the upload");
    assert_eq!(
        textures[0].format,
        TextureFormat::Rgba8Unorm,
        "uploaded linear"
    );
    assert!(
        textures[0].view_formats.is_empty(),
        "no view format is asked of the device: {:?}",
        textures[0].view_formats
    );
    assert!(copy.owns_texture, "the linear form owns its texture");
}

/// **On a device without view formats, the sRGB form is an upload of its own.**
///
/// It is made from the decoded texture, in the sRGB format and with no view
/// format asked: the copy owns that texture, its view is of it, and nothing
/// else is uploaded.
#[test]
fn on_a_device_without_view_formats_the_srgb_form_is_an_upload_of_its_own() {
    let device = RecordingDevice::without_view_formats();

    let srgb = own_srgb_copy(&rgba8_texture(2), &device);

    let textures = device.textures();
    assert_eq!(
        textures.len(),
        1,
        "one upload, no linear base: {textures:?}"
    );
    let upload = &textures[0];
    assert_eq!(srgb.texture, upload.id, "the copy holds its own upload");
    assert_eq!(
        upload.format,
        TextureFormat::Rgba8UnormSrgb,
        "uploaded in the sRGB format"
    );
    assert!(
        upload.view_formats.is_empty(),
        "no view format is asked of the device: {:?}",
        upload.view_formats
    );
    assert_eq!(upload.size.width, 2, "the source's pixels are uploaded");
    assert!(srgb.owns_texture, "the sRGB form owns its upload");
    assert_eq!(
        srgb.format,
        TextureFormat::Rgba8UnormSrgb,
        "the copy records its upload's format"
    );
    let view = device
        .view(srgb.view)
        .expect("the sRGB copy's view was made");
    assert_eq!(view.texture, srgb.texture, "its view is of its own upload");
}

/// **An sRGB upload of its own keeps a source format that has no sRGB twin.**
///
/// A half-float texture has no sRGB format: its sRGB form is uploaded in the
/// source's own format.
#[test]
fn an_srgb_upload_of_its_own_keeps_a_format_with_no_srgb_twin() {
    let device = RecordingDevice::without_view_formats();

    let srgb = own_srgb_copy(&texture_in(TextureFormat::Rgba16Float, 2), &device);

    let textures = device.textures();
    assert_eq!(textures.len(), 1, "one upload: {textures:?}");
    assert_eq!(
        textures[0].format,
        TextureFormat::Rgba16Float,
        "uploaded in the source's format"
    );
    assert_eq!(
        srgb.format,
        TextureFormat::Rgba16Float,
        "the copy records its upload's format"
    );
}

/// **On a device without view formats, releasing the sRGB form gives back its view and its texture.**
#[test]
fn on_a_device_without_view_formats_releasing_the_srgb_form_gives_back_its_view_and_texture() {
    let device = RecordingDevice::without_view_formats();
    let srgb = own_srgb_copy(&rgba8_texture(2), &device);
    let mut target: &dyn GraphicsDevice = &device;

    TextureOnGpu::release(&srgb, &mut target);

    assert_eq!(device.destroyed_views(), vec![srgb.view]);
    assert_eq!(
        device.destroyed_textures(),
        vec![srgb.texture],
        "its own upload"
    );
}
