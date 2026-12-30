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

//! Frames drawn without a window and read back, on the adapter a window would
//! get, else the software one. Windows always has the second, so finding
//! neither fails there; elsewhere each test logs it and returns.

use std::borrow::Cow;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use khora_core::math::{Extent2D, LinearRgba};
use khora_core::platform::window::{KhoraWindow, KhoraWindowHandle};
use khora_core::renderer::api::command::{
    LoadOp, Operations, RenderPassColorAttachment, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, StoreOp,
};
use khora_core::renderer::api::device::{GraphicsBackendType, RendererDeviceType};
use khora_core::renderer::api::pipeline::state::ColorWrites;
use khora_core::renderer::api::pipeline::{
    ColorTargetStateDescriptor, MultisampleStateDescriptor, PrimitiveStateDescriptor,
    RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{SampleCount, TextureFormat};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderSourceData};
use khora_core::renderer::traits::{FrameTargets, RenderSystem};
use khora_core::renderer::{GraphicsDevice, RenderError};
use khora_core::telemetry::monitoring::{MonitoredResourceType, ResourceMonitor};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use crate::graphics::wgpu::device::WgpuDevice;
use crate::graphics::wgpu::offscreen::{OffscreenAdapter, OffscreenRenderSystem};
use crate::graphics::wgpu::tests::gpu::exclusive_gpu;

/// The longest side the engine's devices render, whatever the adapter.
const MAX_SIDE: u32 = wgpu::Limits::defaults().max_texture_dimension_2d;

/// A size whose rows, 280 bytes, are padded when a texture is copied out.
const PADDED: Extent2D = size(70, 3);

/// The size of the frames [`Stage::draw_diagonal`] draws: a row per channel, padded.
const DIAGONAL: Extent2D = size(70, 4);

/// Colours an sRGB target holds exactly, and the bytes each one is read as.
const MAGENTA: (LinearRgba, [u8; 4]) = (LinearRgba::new(1.0, 0.0, 1.0, 1.0), [255, 0, 255, 255]);
const CLEAR_GREEN: (LinearRgba, [u8; 4]) = (LinearRgba::new(0.0, 1.0, 0.0, 0.0), [0, 255, 0, 0]);

/// Returns the size of `width` by `height` pixels.
const fn size(width: u32, height: u32) -> Extent2D {
    Extent2D { width, height }
}

/// Returns the bytes of an image of `size` that is `color` everywhere.
fn filled(size: Extent2D, color: [u8; 4]) -> Vec<u8> {
    color.repeat((size.width * size.height) as usize)
}

/// A renderer holding the process's turn on the GPU.
///
/// The turn is declared last, so given back once the renderer is dropped.
struct Stage {
    renderer: OffscreenRenderSystem,
    _turn: MutexGuard<'static, ()>,
}

impl Stage {
    /// Makes the renderer of `test` on the adapter a window would get, else the software one.
    ///
    /// Returns `None` (logged) without either; panics then on Windows, as [`on`](Self::on) does.
    fn new(test: &str, size: Extent2D) -> Option<Self> {
        // The native one first: on Windows, reaching the software adapter
        // opens every graphics card on the way, seconds for each process.
        let adapters = [OffscreenAdapter::Native, OffscreenAdapter::Software];
        Self::on(test, size, &adapters)
    }

    /// Makes the renderer of `test` on the first of `adapters` there is, or `None` (logged).
    ///
    /// Panics when Windows gives none: it ships WARP, so the renderer missed it.
    fn on(test: &str, size: Extent2D, adapters: &[OffscreenAdapter]) -> Option<Self> {
        let turn = exclusive_gpu();
        for &adapter in adapters {
            match OffscreenRenderSystem::new(size, adapter) {
                Ok(renderer) => {
                    return Some(Self {
                        renderer,
                        _turn: turn,
                    })
                }
                Err(e) => log::warn!("{test}: no renderer on {adapter:?} ({e})"),
            }
        }
        if cfg!(windows) {
            panic!("{test}: no renderer on any of {adapters:?}");
        }
        log::warn!("{test}: skipped");
        None
    }

    fn begin(&mut self) -> FrameTargets {
        self.renderer.begin_frame().expect("the frame begins")
    }

    /// Runs a frame that draws nothing and returns its targets.
    fn run_frame(&mut self) -> FrameTargets {
        let targets = self.begin();
        self.renderer.end_frame().expect("the frame ends");
        targets
    }

    /// Runs a frame cleared to `color`, its depth to the far plane, and returns its targets.
    fn clear_frame(&mut self, color: LinearRgba) -> FrameTargets {
        let targets = self.begin();
        let depth = targets.depth.expect("the frame has a depth");
        let depth = RenderPassDepthStencilAttachment {
            view: &depth,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(1.0),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
            base_array_layer: 0,
        };
        self.submit_pass(&targets, color, Some(depth), None);
        self.renderer.end_frame().expect("the frame ends");
        targets
    }

    /// Submits a pass clearing the colour of `targets`, then drawing with `pipeline`.
    fn submit_pass(
        &self,
        targets: &FrameTargets,
        color: LinearRgba,
        depth: Option<RenderPassDepthStencilAttachment<'_>>,
        pipeline: Option<RenderPipelineId>,
    ) {
        let device = self.renderer.graphics_device();
        let colors = [RenderPassColorAttachment {
            view: &targets.color,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(color),
                store: StoreOp::Store,
            },
            base_array_layer: 0,
            base_mip_level: 0,
        }];
        let mut encoder = device.create_command_encoder(Some("offscreen test"));
        {
            let mut pass = encoder
                .begin_render_pass(&RenderPassDescriptor {
                    label: Some("offscreen test"),
                    color_attachments: &colors,
                    depth_stencil_attachment: depth,
                })
                .expect("the pass is begun");
            if let Some(pipeline) = &pipeline {
                pass.set_pipeline(pipeline);
                pass.draw(0..3, 0..1);
            }
        }
        device.submit_command_buffer(encoder.finish().expect("the encoder finishes"));
    }

    /// Runs a frame lighting texel `n` of row `n` in its `n`-th channel alone.
    fn draw_diagonal(&mut self) {
        let pipeline = diagonal_pipeline(self.renderer.graphics_device().as_ref());
        let targets = self.begin();
        self.submit_pass(&targets, MAGENTA.0, None, Some(pipeline));
        self.renderer.end_frame().expect("the frame ends");
    }

    /// Runs a frame whose one draw the device refuses: its pass has a depth, its pipeline none.
    fn draw_refused(&mut self) {
        let pipeline = diagonal_pipeline(self.renderer.graphics_device().as_ref());
        let targets = self.begin();
        let depth = targets.depth.expect("the frame has a depth");
        let depth = RenderPassDepthStencilAttachment {
            view: &depth,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(1.0),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
            base_array_layer: 0,
        };
        self.submit_pass(&targets, CLEAR_GREEN.0, Some(depth), Some(pipeline));
        self.renderer.end_frame().expect("the frame ends");
    }

    /// Asks the device for a buffer named `label` that it refuses: vertices the host maps.
    fn make_refused_buffer(&self, label: &str) {
        let _ = self.gpu().create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
    }

    /// Returns wgpu's message on the first command of `refused` the device refuses.
    ///
    /// The refusal is caught in an error scope, so the device reports nothing.
    fn message_on(&mut self, refused: impl FnOnce(&mut Self)) -> String {
        let scope = self.gpu().push_error_scope(wgpu::ErrorFilter::Validation);
        refused(self);
        match pollster::block_on(scope.pop()) {
            Some(wgpu::Error::Validation { description, .. }) => description.trim().to_owned(),
            other => panic!("the device refuses a command: {other:?}"),
        }
    }

    /// Returns the wgpu device the renderer draws with.
    fn gpu(&self) -> wgpu::Device {
        let opened = self.renderer.opened.as_ref().expect("the renderer is open");
        opened.device.wgpu_device().clone()
    }

    /// Asserts that reading fails with wgpu's `message`, and that the renderer can go on.
    fn assert_read_fails_with(&self, message: &str, when: &str) {
        let read = self.renderer.read_pixels().map(|pixels| pixels.len());
        let Err(error) = read else {
            panic!("{when}: {read:?} bytes are read, though the device said: {message}");
        };
        assert!(!error.is_fatal(), "{when}: {error:?}");
        let RenderError::RenderingFailed(told) = &error else {
            panic!("{when}: {error:?}");
        };
        assert!(told.contains(message), "{when}: {told:?} lacks {message:?}");
    }

    fn pixels(&self) -> Vec<u8> {
        self.renderer.read_pixels().expect("the pixels are read")
    }

    /// Initializes the renderer on a window that cannot be drawn on, and returns its monitors.
    fn init(&mut self) -> Vec<Arc<dyn ResourceMonitor>> {
        self.renderer.init(&NoWindow).expect("it needs no window")
    }
}

/// A window with nothing on screen and no handle to give.
struct NoWindow;

impl HasWindowHandle for NoWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasDisplayHandle for NoWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl KhoraWindow for NoWindow {
    fn inner_size(&self) -> (u32, u32) {
        (640, 480)
    }

    fn scale_factor(&self) -> f64 {
        1.0
    }

    fn refresh_rate_hz(&self) -> Option<f32> {
        None
    }

    fn request_redraw(&self) {}

    fn clone_handle_arc(&self) -> KhoraWindowHandle {
        unreachable!("an offscreen renderer opens no surface")
    }

    fn id(&self) -> u64 {
        0
    }
}

/// Makes the pipeline lighting texel `n` of row `n` in its `n`-th channel alone.
fn diagonal_pipeline(device: &dyn GraphicsDevice) -> RenderPipelineId {
    let module = device
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("diagonal"),
            source: ShaderSourceData::Wgsl(Cow::Borrowed(include_str!(
                "../../../shader/shaders/tests/diagonal.wgsl"
            ))),
        })
        .expect("the device makes the module");
    device
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(Cow::Borrowed("diagonal")),
            vertex_shader_module: module,
            vertex_entry_point: Cow::Borrowed("vs_main"),
            fragment_shader_module: Some(module),
            fragment_entry_point: Some(Cow::Borrowed("fs_main")),
            vertex_buffers_layout: Cow::Borrowed(&[]),
            layout: None,
            primitive_state: PrimitiveStateDescriptor::default(),
            depth_stencil_state: None,
            color_target_states: Cow::Owned(vec![ColorTargetStateDescriptor {
                format: TextureFormat::Rgba8UnormSrgb,
                blend: None,
                write_mask: ColorWrites::ALL,
            }]),
            multisample_state: MultisampleStateDescriptor {
                count: SampleCount::X1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
        })
        .expect("the device makes the pipeline")
}

/// Asserts that `pixels` are a [`DIAGONAL`] frame's, each lit texel in its place.
fn assert_is_the_diagonal(pixels: &[u8]) {
    let Extent2D { width, height } = DIAGONAL;
    assert_eq!(pixels.len(), (width * height * 4) as usize);
    let lit: Vec<_> = (pixels.chunks_exact(4).enumerate())
        .filter(|(_, texel)| *texel != [0; 4])
        .map(|(i, texel)| (i as u32 % width, i as u32 / width, texel))
        .collect();
    assert_eq!(
        lit,
        [
            (0, 0, &[255, 0, 0, 0][..]),
            (1, 1, &[0, 255, 0, 0]),
            (2, 2, &[0, 0, 255, 0]),
            (3, 3, &[0, 0, 0, 255]),
        ]
    );
}

// ─── The pixels ─────────────────────────────────────────────────────────────

/// **A cleared frame reads back as its colour everywhere**, whether or not its rows are padded.
#[test]
fn a_cleared_frame_reads_back_as_its_colour() {
    let Some(mut stage) = Stage::new("a_cleared_frame_reads_back_as_its_colour", PADDED) else {
        return;
    };

    for size in [PADDED, size(64, 3)] {
        stage.renderer.resize(size.width, size.height);
        stage.clear_frame(MAGENTA.0);

        assert!(stage.pixels() == filled(size, MAGENTA.1), "{size:?}");
    }
}

/// **The pixels are the last frame's**, however many times they are read.
#[test]
fn the_pixels_read_are_the_last_frames() {
    let Some(mut stage) = Stage::new("the_pixels_read_are_the_last_frames", PADDED) else {
        return;
    };
    stage.clear_frame(MAGENTA.0);
    assert!(stage.pixels() == filled(PADDED, MAGENTA.1));

    stage.clear_frame(CLEAR_GREEN.0);

    assert!(stage.pixels() == filled(PADDED, CLEAR_GREEN.1));
    assert!(
        stage.pixels() == filled(PADDED, CLEAR_GREEN.1),
        "read again"
    );
}

/// **Rows come from the top and channels as red, green, blue, alpha.**
#[test]
fn rows_and_channels_come_back_in_order() {
    let Some(mut stage) = Stage::new("rows_and_channels_come_back_in_order", DIAGONAL) else {
        return;
    };

    stage.draw_diagonal();

    assert_is_the_diagonal(&stage.pixels());
}

// ─── A refused command ──────────────────────────────────────────────────────

/// **An image missing a refused draw is not read back**: the read fails with wgpu's own message.
#[test]
fn an_image_missing_a_refused_draw_is_not_read_back() {
    let test = "an_image_missing_a_refused_draw_is_not_read_back";
    let Some(mut stage) = Stage::new(test, DIAGONAL) else {
        return;
    };
    stage.clear_frame(MAGENTA.0);
    assert!(stage.pixels() == filled(DIAGONAL, MAGENTA.1), "before it");
    let message = stage.message_on(Stage::draw_refused);

    stage.draw_refused();

    stage.assert_read_fails_with(&message, "after the refused draw");
}

/// **Every read after a refused command tells the first one**, whatever is
/// refused, drawn or resized since; the frames themselves go on.
#[test]
fn every_read_after_a_refused_command_tells_the_first_one() {
    let test = "every_read_after_a_refused_command_tells_the_first_one";
    let Some(mut stage) = Stage::new(test, PADDED) else {
        return;
    };
    let first = stage.message_on(|stage| stage.make_refused_buffer("first refused"));
    stage.clear_frame(MAGENTA.0);

    stage.make_refused_buffer("first refused");
    stage.assert_read_fails_with(&first, "after the refused buffer");
    stage.assert_read_fails_with(&first, "read again");

    stage.make_refused_buffer("second refused");
    stage.assert_read_fails_with(&first, "after a second refused buffer");

    stage.renderer.resize(33, 5);
    stage.clear_frame(CLEAR_GREEN.0);
    stage.assert_read_fails_with(&first, "after a whole frame at another size");
}

// ─── The targets ────────────────────────────────────────────────────────────

/// **A frame has the size asked for**, an sRGB colour and a depth.
#[test]
fn a_frame_has_the_size_and_the_formats_of_its_renderer() {
    let test = "a_frame_has_the_size_and_the_formats_of_its_renderer";
    let Some(mut stage) = Stage::new(test, PADDED) else {
        return;
    };

    let targets = stage.begin();

    assert_eq!(targets.size, PADDED);
    assert_eq!(targets.color_format, TextureFormat::Rgba8UnormSrgb);
    assert!(targets.depth.is_some());
    assert_eq!(targets.depth_format, Some(TextureFormat::Depth32Float));
}

/// **Frames of one size are drawn into the same views.**
#[test]
fn frames_of_one_size_share_their_views() {
    let Some(mut stage) = Stage::new("frames_of_one_size_share_their_views", PADDED) else {
        return;
    };

    let first = stage.run_frame();
    let second = stage.run_frame();

    assert_eq!((second.color, second.depth), (first.color, first.depth));
}

/// **A resize waits for the next frame**, which is drawn and read at the new size.
#[test]
fn a_resize_waits_for_the_next_frame() {
    let Some(mut stage) = Stage::new("a_resize_waits_for_the_next_frame", PADDED) else {
        return;
    };
    stage.clear_frame(MAGENTA.0);
    let resized = size(33, 5);

    stage.renderer.resize(resized.width, resized.height);
    assert!(
        stage.pixels() == filled(PADDED, MAGENTA.1),
        "the last frame keeps its size"
    );
    let targets = stage.clear_frame(CLEAR_GREEN.0);

    assert_eq!(targets.size, resized);
    assert!(stage.pixels() == filled(resized, CLEAR_GREEN.1));
}

/// **A resize to a zero side is ignored**: the frame keeps its size and its views.
#[test]
fn a_resize_to_a_zero_side_changes_nothing() {
    let Some(mut stage) = Stage::new("a_resize_to_a_zero_side_changes_nothing", PADDED) else {
        return;
    };
    let before = stage.run_frame();

    for (width, height) in [(0, 5), (5, 0), (0, 0)] {
        stage.renderer.resize(width, height);
        let after = stage.clear_frame(MAGENTA.0);

        assert_eq!(after.size, PADDED, "{width}x{height}");
        assert_eq!((after.color, after.depth), (before.color, before.depth));
        assert!(stage.pixels() == filled(PADDED, MAGENTA.1));
    }
}

/// **A resize past the device's limit is brought to it**, the other side kept.
#[test]
fn a_resize_past_the_devices_limit_is_brought_to_it() {
    let test = "a_resize_past_the_devices_limit_is_brought_to_it";
    let Some(mut stage) = Stage::new(test, PADDED) else {
        return;
    };

    for (asked, made) in [
        (size(MAX_SIDE + 1, 2), size(MAX_SIDE, 2)),
        (size(2, MAX_SIDE + 1), size(2, MAX_SIDE)),
    ] {
        stage.renderer.resize(asked.width, asked.height);
        let targets = stage.clear_frame(MAGENTA.0);

        assert_eq!(targets.size, made);
        assert!(stage.pixels() == filled(made, MAGENTA.1), "{made:?}");
    }
}

/// **A size the device cannot render is refused**, not brought to one it can.
#[test]
fn a_renderer_of_a_size_the_device_cannot_render_is_refused() {
    let test = "a_renderer_of_a_size_the_device_cannot_render_is_refused";
    // The longest side is granted, so the refusals below are the size's.
    let Some(stage) = Stage::new(test, size(MAX_SIDE, 1)) else {
        return;
    };
    drop(stage);
    let _turn = exclusive_gpu();

    for refused in [
        size(0, 4),
        size(4, 0),
        size(MAX_SIDE + 1, 1),
        size(1, MAX_SIDE + 1),
    ] {
        let made = OffscreenRenderSystem::new(refused, OffscreenAdapter::Native);

        assert!(
            matches!(made, Err(RenderError::InitializationFailed(_))),
            "{refused:?}: {made:?}"
        );
    }
}

// ─── The renderer's life ────────────────────────────────────────────────────

/// **Frames count from one as they end**, not as they begin.
#[test]
fn frames_count_from_one_as_they_end() {
    let Some(mut stage) = Stage::new("frames_count_from_one_as_they_end", PADDED) else {
        return;
    };

    for frame in 1..=3 {
        stage.begin();
        assert_eq!(
            stage.renderer.get_last_frame_stats().frame_number,
            frame - 1
        );
        let ended = stage.renderer.end_frame().expect("the frame ends");

        assert_eq!(ended.frame_number, frame);
        assert_eq!(stage.renderer.get_last_frame_stats().frame_number, frame);
    }
}

/// **The software adapter is the platform's own**, WARP on Windows, and its frames read back in order.
#[test]
fn the_software_adapter_draws_on_the_processor() {
    let test = "the_software_adapter_draws_on_the_processor";
    let Some(mut stage) = Stage::on(test, DIAGONAL, &[OffscreenAdapter::Software]) else {
        return;
    };

    let adapter = (stage.renderer.get_adapter_info()).expect("it runs on an adapter");

    let backend = if cfg!(windows) {
        GraphicsBackendType::Dx12
    } else {
        GraphicsBackendType::Vulkan
    };
    assert_eq!(adapter.device_type, RendererDeviceType::Cpu, "{adapter:?}");
    assert_eq!(adapter.backend_type, backend, "{adapter:?}");
    stage.draw_diagonal();
    assert_is_the_diagonal(&stage.pixels());
}

/// **Initializing asks nothing of the window**: it returns the video memory's
/// monitor and leaves the frames as they were made.
#[test]
fn initializing_asks_nothing_of_the_window() {
    let Some(mut stage) = Stage::new("initializing_asks_nothing_of_the_window", PADDED) else {
        return;
    };
    let before = stage.run_frame();

    let monitors = stage.init();

    let watched: Vec<_> = monitors.iter().map(|m| m.resource_type()).collect();
    assert_eq!(watched, [MonitoredResourceType::Vram]);
    let after = stage.run_frame();
    assert_eq!(after.size, PADDED, "not the window's");
    assert_eq!((after.color, after.depth), (before.color, before.depth));
}

/// **A shut down renderer refuses its calls without a panic**, a second shutdown included.
#[test]
fn a_shut_down_renderer_refuses_its_calls() {
    let Some(mut stage) = Stage::new("a_shut_down_renderer_refuses_its_calls", PADDED) else {
        return;
    };
    stage.clear_frame(MAGENTA.0);

    for shutdown in ["first", "second"] {
        stage.renderer.shutdown();

        let begun = stage.renderer.begin_frame();
        assert!(
            matches!(begun, Err(RenderError::NotInitialized)),
            "{shutdown}: {begun:?}"
        );
        let read = stage.renderer.read_pixels();
        assert!(
            matches!(read, Err(RenderError::NotInitialized)),
            "{shutdown}: {read:?}"
        );
        assert!(stage.renderer.get_adapter_info().is_none(), "{shutdown}");
    }
}

/// **A lost device begins no frame and ends none**, saying it is lost.
#[test]
fn a_lost_device_refuses_its_frames() {
    let Some(mut stage) = Stage::new("a_lost_device_refuses_its_frames", PADDED) else {
        return;
    };
    let monitors = stage.init();
    let device = (monitors[0].as_any().downcast_ref::<WgpuDevice>())
        .expect("the device monitors its own memory");
    stage.begin();

    device.wgpu_device().destroy();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !device.is_device_lost() {
        assert!(Instant::now() < deadline, "wgpu reports the loss");
        device.poll_device_blocking();
    }

    let ended = stage.renderer.end_frame();
    assert!(matches!(ended, Err(RenderError::DeviceLost)), "{ended:?}");
    let begun = stage.renderer.begin_frame();
    assert!(matches!(begun, Err(RenderError::DeviceLost)), "{begun:?}");
}
