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

//! What an offscreen renderer does around a finished frame: before the first
//! one, amid one, after a shutdown, on a device lost unnoticed, and what it
//! leaves registered. Run on the adapter a window would get, else the software
//! one; without either each test logs it and returns, and fails on Windows.

use std::sync::MutexGuard;

use khora_core::math::{Extent2D, LinearRgba};
use khora_core::platform::window::{KhoraWindow, KhoraWindowHandle};
use khora_core::renderer::api::command::{
    LoadOp, Operations, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
};
use khora_core::renderer::traits::{FrameTargets, RenderSystem};
use khora_core::renderer::RenderError;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use crate::graphics::wgpu::device::WgpuDevice;
use crate::graphics::wgpu::offscreen::{OffscreenAdapter, OffscreenRenderSystem};
use crate::graphics::wgpu::tests::gpu::exclusive_gpu;

const SIZE: Extent2D = Extent2D {
    width: 70,
    height: 3,
};
const OTHER: Extent2D = Extent2D {
    width: 33,
    height: 5,
};

/// A colour an sRGB target holds exactly, and the bytes it is read as.
const MAGENTA: LinearRgba = LinearRgba::new(1.0, 0.0, 1.0, 1.0);
const MAGENTA_BYTES: [u8; 4] = [255, 0, 255, 255];

/// Returns the bytes of an image of `size` that is `color` everywhere.
fn filled(size: Extent2D, color: [u8; 4]) -> Vec<u8> {
    color.repeat((size.width * size.height) as usize)
}

/// Makes a renderer of [`SIZE`] with the process's turn on the GPU, to be dropped after it.
///
/// Returns `None` (logged) without any adapter; panics then on Windows, which ships one.
fn renderer(test: &str) -> Option<(MutexGuard<'static, ()>, OffscreenRenderSystem)> {
    let turn = exclusive_gpu();
    let made = OffscreenRenderSystem::new(SIZE, OffscreenAdapter::Native)
        .or_else(|_| OffscreenRenderSystem::new(SIZE, OffscreenAdapter::Software));
    match made {
        Ok(renderer) => Some((turn, renderer)),
        Err(e) => {
            if cfg!(windows) {
                panic!("{test}: no renderer ({e})");
            }
            log::warn!("{test}: no renderer ({e}), skipped");
            None
        }
    }
}

/// Submits a pass clearing the colour of `targets` to magenta.
fn clear_to_magenta(renderer: &OffscreenRenderSystem, targets: &FrameTargets) {
    let device = renderer.graphics_device();
    let colors = [RenderPassColorAttachment {
        view: &targets.color,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(MAGENTA),
            store: StoreOp::Store,
        },
        base_array_layer: 0,
        base_mip_level: 0,
    }];
    let mut encoder = device.create_command_encoder(Some("offscreen test"));
    drop(
        encoder
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("offscreen test"),
                color_attachments: &colors,
                depth_stencil_attachment: None,
            })
            .expect("the pass is begun"),
    );
    device.submit_command_buffer(encoder.finish().expect("the encoder finishes"));
}

/// Runs a frame cleared to magenta.
fn magenta_frame(renderer: &mut OffscreenRenderSystem) {
    let targets = renderer.begin_frame().expect("the frame begins");
    clear_to_magenta(renderer, &targets);
    renderer.end_frame().expect("the frame ends");
}

/// Returns the device `renderer` holds.
fn device_of(renderer: &OffscreenRenderSystem) -> WgpuDevice {
    let opened = renderer.opened.as_ref().expect("the renderer is open");
    (*opened.device).clone()
}

/// Returns how many views `device` has registered.
fn views_on(device: &WgpuDevice) -> usize {
    (device.with_registry(|registry| registry.texture_views.len())).expect("the registry reads")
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

/// **Before the first frame the pixels are transparent black**, at the size asked.
#[test]
fn before_the_first_frame_the_pixels_are_transparent_black() {
    let test = "before_the_first_frame_the_pixels_are_transparent_black";
    let Some((_turn, renderer)) = renderer(test) else {
        return;
    };

    let pixels = renderer.read_pixels().expect("the pixels are read");

    assert!(pixels == filled(SIZE, [0; 4]));
}

/// **Rows come back whole on either side of the copy's alignment**, 64 pixels a step.
#[test]
fn rows_of_any_width_come_back_whole() {
    let Some((_turn, mut renderer)) = renderer("rows_of_any_width_come_back_whole") else {
        return;
    };

    for width in [1, 63, 64, 65, 127, 128, 129] {
        let size = Extent2D { width, height: 3 };
        renderer.resize(size.width, size.height);
        magenta_frame(&mut renderer);

        let pixels = renderer.read_pixels().expect("the pixels are read");
        assert!(pixels == filled(size, MAGENTA_BYTES), "{width} wide");
    }
}

/// **A resize amid a frame leaves that frame its targets**: it is drawn, ended and read at its own size.
#[test]
fn a_resize_amid_a_frame_waits_for_the_next() {
    let Some((_turn, mut renderer)) = renderer("a_resize_amid_a_frame_waits_for_the_next") else {
        return;
    };
    let targets = renderer.begin_frame().expect("the frame begins");

    renderer.resize(OTHER.width, OTHER.height);
    clear_to_magenta(&renderer, &targets);
    renderer.end_frame().expect("the frame ends");

    let pixels = renderer.read_pixels().expect("the pixels are read");
    assert!(pixels == filled(SIZE, MAGENTA_BYTES));
    let next = renderer.begin_frame().expect("the next frame begins");
    assert_eq!(next.size, OTHER);
}

/// **A frame begun and never ended is not counted**, and the next one is drawn into the same views.
#[test]
fn a_frame_never_ended_is_not_counted() {
    let Some((_turn, mut renderer)) = renderer("a_frame_never_ended_is_not_counted") else {
        return;
    };

    let given_up = renderer.begin_frame().expect("the frame begins");
    let begun = renderer.begin_frame().expect("the next frame begins");
    let stats = renderer.end_frame().expect("the next frame ends");

    assert_eq!((begun.color, begun.depth), (given_up.color, given_up.depth));
    assert_eq!(stats.frame_number, 1);
}

/// **Only the present targets are registered on the device**: resizes give the old ones back, a shutdown all.
#[test]
fn only_the_present_targets_stay_on_the_device() {
    let Some((_turn, mut renderer)) = renderer("only_the_present_targets_stay_on_the_device")
    else {
        return;
    };
    let device = device_of(&renderer);
    assert_eq!(views_on(&device), 2, "a colour and a depth");

    for size in [OTHER, SIZE, OTHER] {
        renderer.resize(size.width, size.height);
        magenta_frame(&mut renderer);
        renderer.read_pixels().expect("the pixels are read");
        assert_eq!(views_on(&device), 2, "after a resize to {size:?}");
    }
    renderer.shutdown();

    assert_eq!(views_on(&device), 0, "after a shutdown");
}

/// **A shut down renderer ends no frame and opens nothing again**, resized or not, and counts nothing more.
#[test]
fn a_shut_down_renderer_stays_shut() {
    let Some((_turn, mut renderer)) = renderer("a_shut_down_renderer_stays_shut") else {
        return;
    };
    magenta_frame(&mut renderer);
    renderer.begin_frame().expect("the frame begins");
    renderer.shutdown();

    renderer.resize(OTHER.width, OTHER.height);

    let ended = renderer.end_frame();
    assert!(
        matches!(ended, Err(RenderError::NotInitialized)),
        "{ended:?}"
    );
    let initialized = renderer.init(&NoWindow).map(|monitors| monitors.len());
    assert!(
        matches!(initialized, Err(RenderError::NotInitialized)),
        "{initialized:?}"
    );
    let begun = renderer.begin_frame();
    assert!(
        matches!(begun, Err(RenderError::NotInitialized)),
        "{begun:?}"
    );
    assert_eq!(renderer.get_last_frame_stats().frame_number, 1);
}

/// **A frame does not begin on a device lost since the last one**, though nothing noticed the loss before.
#[test]
fn a_frame_does_not_begin_on_a_device_lost_since_the_last() {
    let test = "a_frame_does_not_begin_on_a_device_lost_since_the_last";
    let Some((_turn, mut renderer)) = renderer(test) else {
        return;
    };
    magenta_frame(&mut renderer);

    let device = device_of(&renderer);
    device.wgpu_device().destroy();
    let begun = renderer.begin_frame();

    let known = device.is_device_lost();
    assert!(
        matches!(begun, Err(RenderError::DeviceLost)),
        "the loss is known: {known}, yet {begun:?}"
    );
}

/// **Reading a device lost since the last frame is an error**, never an image nor a panic.
#[test]
fn reading_a_device_lost_since_the_last_frame_is_an_error() {
    let test = "reading_a_device_lost_since_the_last_frame_is_an_error";
    let Some((_turn, mut renderer)) = renderer(test) else {
        return;
    };
    magenta_frame(&mut renderer);

    device_of(&renderer).wgpu_device().destroy();
    let read = renderer.read_pixels().map(|pixels| pixels.len());

    assert!(read.is_err(), "{read:?} bytes");
    let again = renderer.read_pixels().map(|pixels| pixels.len());
    assert!(matches!(again, Err(RenderError::DeviceLost)), "{again:?}");
}
