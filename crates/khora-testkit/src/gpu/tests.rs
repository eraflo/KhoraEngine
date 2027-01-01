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

//! What a fake GPU notes, holds and refuses.

use std::borrow::Cow;

use khora_core::math::{Extent3D, LinearRgba, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupEntry, BindGroupId, BindGroupLayoutId, BindingResource,
    BufferBinding, LoadOp, Operations, RenderPassColorAttachment, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, StoreOp,
};
use khora_core::renderer::api::pipeline::{ComputePipelineDescriptor, RenderPipelineId};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, BufferUsage, ImageAspect, IndexFormat, SampleCount,
    TextureDescriptor, TextureDimension, TextureFormat, TextureId, TextureUsage,
    TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId, ShaderSourceData};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::{GraphicsDevice, RenderPassError};

use super::{Ask, BoundResource, FakeGpu, GpuKind, Start};

/// Makes a buffer of `size` bytes named `label`.
fn buffer(gpu: &FakeGpu, label: &'static str, size: u64) -> Result<BufferId, ResourceError> {
    gpu.create_buffer(&BufferDescriptor {
        label: Some(Cow::Borrowed(label)),
        size,
        usage: BufferUsage::UNIFORM,
        mapped_at_creation: false,
    })
}

/// A view of a whole texture.
const WHOLE: TextureViewDescriptor<'static> = TextureViewDescriptor {
    label: None,
    format: None,
    dimension: None,
    aspect: ImageAspect::All,
    base_mip_level: 0,
    mip_level_count: None,
    base_array_layer: 0,
    array_layer_count: None,
};

/// Makes a texture of one texel.
fn texture(gpu: &FakeGpu) -> TextureId {
    gpu.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3D {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: SampleCount::X1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsage::TEXTURE_BINDING,
        view_formats: Cow::Borrowed(&[]),
    })
    .unwrap()
}

/// Opens a pass clearing `view`, and runs `draw` in it.
fn pass(
    gpu: &FakeGpu,
    view: TextureViewId,
    draw: impl FnOnce(&mut dyn khora_core::renderer::traits::RenderPass),
) -> Result<(), RenderPassError> {
    let mut encoder = gpu.create_command_encoder(None);
    let colors = [RenderPassColorAttachment {
        view: &view,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(LinearRgba::BLACK),
            store: StoreOp::Store,
        },
        base_array_layer: 0,
        base_mip_level: 2,
    }];
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("pass"),
        color_attachments: &colors,
        depth_stencil_attachment: None,
    })?;
    draw(&mut *pass);
    Ok(())
}

#[test]
fn what_is_made_is_numbered_named_and_held_until_destroyed() {
    let gpu = FakeGpu::new();
    let first = buffer(&gpu, "first", 8).unwrap();
    let second = buffer(&gpu, "second", 16).unwrap();

    gpu.destroy_buffer(first).unwrap();

    let made: Vec<_> = gpu.made().into_iter().map(|m| (m.id, m.label)).collect();
    assert_eq!(made, [(1, "first".to_owned()), (2, "second".to_owned())]);
    let alive = gpu.alive_of(GpuKind::Buffer);
    assert_eq!(
        (alive.len(), alive[0].id, alive[0].size()),
        (1, second.0, 16)
    );
    assert!(gpu.is_destroyed(GpuKind::Buffer, first.0));
}

#[test]
fn destroying_what_is_not_held_is_noted_and_refused() {
    let gpu = FakeGpu::new();
    let made = buffer(&gpu, "b", 4).unwrap();
    gpu.destroy_buffer(made).unwrap();

    let again = gpu.destroy_buffer(made);

    assert!(matches!(again, Err(ResourceError::NotFound)), "{again:?}");
    assert_eq!(gpu.destroyed_of(GpuKind::Buffer), [made.0, made.0]);
}

#[test]
fn the_nth_object_asked_from_now_is_refused_and_the_next_is_made() {
    let gpu = FakeGpu::new();
    buffer(&gpu, "before", 4).unwrap();
    gpu.refuse_the(2, &[GpuKind::Buffer]);

    let asked = ["a", "b", "c"].map(|label| buffer(&gpu, label, 4).is_ok());

    assert_eq!(asked, [true, false, true]);
    assert_eq!(gpu.asked(&[GpuKind::Buffer]), 4);
    assert_eq!(gpu.made_of(GpuKind::Buffer).len(), 3);
}

#[test]
fn a_write_and_a_pass_are_refused_as_an_object_is() {
    let gpu = FakeGpu::new();
    let made = buffer(&gpu, "b", 4).unwrap();
    gpu.refuse_when(|ask| matches!(ask, Ask::WriteBuffer(_) | Ask::Pass(_)));

    let view = TextureViewId(7);
    assert!(gpu.write_buffer(made, 0, &[1]).is_err());
    let refused = pass(&gpu, view, |_| panic!("the pass is refused"));
    assert_eq!(
        refused,
        Err(RenderPassError::UnknownColorView { index: 0, view })
    );
    assert!(gpu.writes().is_empty() && gpu.passes().is_empty());

    gpu.refuse_nothing();
    gpu.write_buffer(made, 0, &[1]).unwrap();
    pass(&gpu, view, |_| {}).unwrap();
    assert_eq!((gpu.writes().len(), gpu.passes().len()), (1, 1));
}

#[test]
fn a_refused_attachment_is_the_one_the_pass_fails_on() {
    let gpu = FakeGpu::new();
    let (color, gone) = (TextureViewId(7), TextureViewId(8));
    gpu.refuse_when(move |ask| matches!(ask, Ask::Attach(view) if view == gone));

    assert_eq!(pass(&gpu, color, |_| {}), Ok(()));
    assert_eq!(
        pass(&gpu, gone, |_| {}),
        Err(RenderPassError::UnknownColorView {
            index: 0,
            view: gone
        })
    );

    let mut encoder = gpu.create_command_encoder(None);
    let refused = encoder.begin_render_pass(&RenderPassDescriptor {
        label: None,
        color_attachments: &[],
        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
            view: &gone,
            depth_ops: None,
            stencil_ops: None,
            base_array_layer: 0,
        }),
    });
    assert_eq!(
        refused.err(),
        Some(RenderPassError::UnknownDepthView { view: gone })
    );
}

#[test]
fn a_pipeline_is_built_only_from_a_module_held() {
    let gpu = FakeGpu::new();
    let build = |module: ShaderModuleId| {
        gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: None,
            layout: None,
            shader_module: module,
            entry_point: Cow::Borrowed("main"),
        })
    };
    let source = ShaderSourceData::Wgsl(Cow::Borrowed("fn main() {}"));
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: None,
            source,
        })
        .unwrap();

    assert!(build(module).is_ok());
    gpu.destroy_shader_module(module).unwrap();
    assert!(matches!(build(module), Err(ResourceError::NotFound)));
}

#[test]
fn a_draw_keeps_what_was_bound_when_it_was_made() {
    static FIRST: BindGroupId = BindGroupId(1);
    static SECOND: BindGroupId = BindGroupId(2);
    static INDICES: BufferId = BufferId(4);
    let gpu = FakeGpu::new();
    pass(&gpu, TextureViewId(7), |pass| {
        pass.set_pipeline(&RenderPipelineId(3));
        pass.set_bind_group(0, &FIRST, &[]);
        pass.draw(0..3, 0..1);
        pass.set_bind_group(0, &SECOND, &[64]);
        pass.set_index_buffer(&INDICES, 0, IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..2);
    })
    .unwrap();

    let draws = gpu.draws();
    let bound: Vec<_> = draws
        .iter()
        .map(|d| (d.seq, d.indexed, d.group(0)))
        .collect();
    assert_eq!(bound, [(0, false, FIRST), (1, true, SECOND)]);
    assert_eq!(draws[1].pipeline, Some(RenderPipelineId(3)));
    let recorded = gpu.passes().remove(0);
    assert_eq!(recorded.bind_group(0), Some(SECOND));
    assert_eq!(recorded.bind_groups[1].offsets, [64]);
    assert_eq!(recorded.index_buffers, [INDICES]);
    assert_eq!(recorded.colors[0].mip_level, 2);
    assert_eq!(recorded.colors[0].start, Start::Clear(LinearRgba::BLACK));
}

#[test]
fn the_contents_of_a_buffer_are_its_writes_in_order() {
    let gpu = FakeGpu::new();
    let made = buffer(&gpu, "b", 4).unwrap();

    gpu.write_buffer(made, 0, &[1, 2, 3]).unwrap();
    gpu.write_buffer(made, 1, &[9]).unwrap();

    assert_eq!(gpu.contents(made), [1, 9, 3, 0]);
    assert_eq!(gpu.last_write_at(made, 1), [9]);
}

#[test]
fn what_is_done_aside_is_held_and_not_counted() {
    let gpu = FakeGpu::new();
    let watched = buffer(&gpu, "watched", 4).unwrap();
    let aside = gpu.aside(|| {
        gpu.destroy_buffer(watched).unwrap();
        buffer(&gpu, "aside", 4).unwrap()
    });

    assert_eq!(gpu.made().len(), 1);
    assert!(gpu.destroyed().is_empty());
    let alive: Vec<usize> = gpu.alive().iter().map(|made| made.id).collect();
    assert_eq!(alive, [aside.0]);
    gpu.destroy_buffer(aside).unwrap();
}

#[test]
fn what_is_forgotten_is_still_held() {
    let gpu = FakeGpu::new();
    let made = buffer(&gpu, "b", 2).unwrap();
    gpu.write_buffer(made, 0, &[5]).unwrap();

    gpu.forget();

    assert!(gpu.events().is_empty());
    assert_eq!(gpu.contents(made), [5, 0]);
    assert_eq!(buffer(&gpu, "next", 2).unwrap().0, made.0 + 1);
    assert_eq!(gpu.bound_at(BindGroupId(made.0), 0), None::<BoundResource>);
}

#[test]
fn a_copy_runs_when_its_buffer_is_submitted() {
    let gpu = FakeGpu::new();
    let size = Extent3D {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let buffers = [1, 2].map(|source| {
        let mut encoder = gpu.create_command_encoder(None);
        let at = Origin3D::default();
        encoder.copy_texture_to_texture(TextureId(source), at, TextureId(9), at, size);
        encoder.finish().expect("it finishes")
    });
    assert!(gpu.copies().is_empty());

    gpu.submit_command_buffer(buffers[1]);

    let sources: Vec<TextureId> = gpu.copies().iter().map(|copy| copy.source).collect();
    assert_eq!(sources, [TextureId(2)]);
}

#[test]
fn an_unfinishable_gpu_gives_no_command_buffer() {
    let gpu = FakeGpu::unfinishable();

    assert_eq!(gpu.create_command_encoder(None).finish(), None);
    assert_eq!((gpu.opened().len(), gpu.finished().len()), (1, 0));
}

#[test]
fn a_destroyed_buffer_takes_no_write() {
    let gpu = FakeGpu::new();
    let gone = buffer(&gpu, "gone", 4).unwrap();
    gpu.destroy_buffer(gone).unwrap();

    let written = gpu.write_buffer(gone, 0, &[1]);

    assert!(
        matches!(written, Err(ResourceError::NotFound)),
        "{written:?}"
    );
}

#[test]
fn a_write_past_the_end_of_a_buffer_is_refused() {
    let gpu = FakeGpu::new();
    let small = buffer(&gpu, "small", 4).unwrap();

    let written = gpu.write_buffer(small, 2, &[1, 2, 3, 4]);

    assert!(
        matches!(written, Err(ResourceError::OutOfBounds)),
        "{written:?}"
    );
}

#[test]
fn a_bind_group_binds_no_destroyed_buffer() {
    let gpu = FakeGpu::new();
    let gone = buffer(&gpu, "gone", 4).unwrap();
    gpu.destroy_buffer(gone).unwrap();

    let bound = gpu.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: BindGroupLayoutId(7),
        entries: &[BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: gone,
                offset: 0,
                size: None,
            }),
            _phantom: std::marker::PhantomData,
        }],
    });

    assert!(matches!(bound, Err(ResourceError::NotFound)), "{bound:?}");
}

#[test]
fn a_destroyed_texture_takes_no_texel_and_no_view() {
    let gpu = FakeGpu::new();
    let gone = texture(&gpu);
    gpu.destroy_texture(gone).unwrap();

    let one = Extent3D {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let written = gpu.write_texture(gone, &[0; 4], Some(4), Origin3D::default(), one);
    let viewed = gpu.create_texture_view(gone, &WHOLE);

    assert!(
        matches!(written, Err(ResourceError::NotFound)),
        "{written:?}"
    );
    assert!(matches!(viewed, Err(ResourceError::NotFound)), "{viewed:?}");
}

#[test]
fn a_pass_writes_no_destroyed_view() {
    let gpu = FakeGpu::new();
    let view = gpu.create_texture_view(texture(&gpu), &WHOLE).unwrap();
    gpu.destroy_texture_view(view).unwrap();

    assert_eq!(
        pass(&gpu, view, |_| {}),
        Err(RenderPassError::UnknownColorView { index: 0, view })
    );
}

#[test]
fn a_copy_recorded_before_a_forget_runs_when_it_is_submitted_after() {
    let gpu = FakeGpu::new();
    let one = Extent3D {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let mut encoder = gpu.create_command_encoder(None);
    let at = Origin3D::default();
    encoder.copy_texture_to_texture(TextureId(1), at, TextureId(2), at, one);
    let recorded = encoder.finish().expect("it finishes");
    gpu.forget();

    gpu.submit_command_buffer(recorded);

    assert_eq!(gpu.copies().len(), 1);
}

#[test]
#[should_panic(expected = "uses Texture 1, which was destroyed")]
fn a_copy_of_a_destroyed_texture_stops_the_test() {
    let gpu = FakeGpu::new();
    let (gone, kept) = (texture(&gpu), texture(&gpu));
    gpu.destroy_texture(gone).unwrap();
    let one = Extent3D {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let at = Origin3D::default();

    let mut encoder = gpu.create_command_encoder(None);
    encoder.copy_texture_to_texture(gone, at, kept, at, one);
}

#[test]
#[should_panic(expected = "uses Buffer 1, which was destroyed")]
fn a_draw_from_a_destroyed_buffer_stops_the_test() {
    static GONE: BufferId = BufferId(1);
    let gpu = FakeGpu::new();
    assert_eq!(buffer(&gpu, "vertices", 4).ok(), Some(GONE));
    gpu.destroy_buffer(GONE).unwrap();

    let _ = pass(&gpu, TextureViewId(7), |pass| {
        pass.set_vertex_buffer(0, &GONE, 0);
    });
}
