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

//! Whole frames on a hidden window: what a frame is drawn into, how the window
//! and the viewport follow their sizes, and what egui is handed. Without a
//! window or an adapter that shows on it each test logs why and returns.

use super::*;
use crate::graphics::shader::EGUI_WGSL;
use crate::graphics::wgpu::tests::gpu::exclusive_gpu;
use crate::platform::winit::window::{WinitWindow, WinitWindowBuilder};
use crate::ui::egui::overlay::{EguiFrameRenderState, EguiOverlay};
use khora_core::platform::window::KhoraWindow;
use khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_core::renderer::traits::FrameTargets;
use khora_core::renderer::GraphicsDevice;
use khora_core::ui::editor::overlay::{EditorOverlay, OverlayError, OverlayScreenDescriptor};
use std::any::Any;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::window::WindowId;

const SCREEN: OverlayScreenDescriptor = OverlayScreenDescriptor {
    width_px: 1,
    height_px: 1,
    scale_factor: 1.0,
};

/// A render system initialized on a hidden window, dropped before it.
struct Stage<'a> {
    system: WgpuRenderSystem,
    window: WinitWindow,
    event_loop: &'a ActiveEventLoop,
}

impl Stage<'_> {
    fn device(&self) -> Arc<WgpuDevice> {
        self.system.wgpu_device.clone().expect("initialized")
    }

    fn begin(&mut self) -> FrameTargets {
        self.system.begin_frame().expect("the frame begins")
    }

    /// Runs a frame that draws nothing and returns its number.
    fn run_frame(&mut self) -> u64 {
        self.begin();
        self.system.end_frame().expect("it ends").frame_number
    }

    /// Creates the viewport target at `size`, returning the egui texture showing it.
    fn create_viewport(&mut self, size: (u32, u32)) -> egui::TextureId {
        let mut egui: EguiOverlay = (self.system)
            .create_editor_overlay(self.event_loop, EGUI_WGSL)
            .expect("the overlay is made");
        (self.system)
            .create_viewport_target(size.0, size.1, &mut egui)
            .expect("the viewport is made")
    }

    /// Returns the size of the texture `view` shows, `None` when the device does not know it.
    fn size_of(&self, view: TextureViewId) -> Option<(u32, u32)> {
        let view = self.device().get_wgpu_texture_view(&view)?;
        Some((view.texture().width(), view.texture().height()))
    }

    /// Returns how many views and textures the device knows.
    fn known(&self) -> (usize, usize) {
        self.device()
            .with_registry(|r| (r.texture_views.len(), r.textures.len()))
            .expect("the registry is sound")
    }
}

/// Runs its body once, in a running event loop, then ends the loop.
struct Once<F>(Option<F>);

impl<F: FnOnce(&ActiveEventLoop)> ApplicationHandler for Once<F> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(body) = self.0.take() {
            body(event_loop);
        }
        event_loop.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

/// An overlay that draws nothing: it keeps the views it is handed, or refuses the frame.
#[derive(Default)]
struct Handed {
    views: Vec<(egui::TextureId, (u32, u32))>,
    drawn_on: (u32, u32),
    refuses: bool,
}

impl EditorOverlay for Handed {
    fn handle_window_event(&mut self, _: &dyn Any, _: &dyn Any) -> bool {
        false
    }

    fn begin_frame(&mut self, _: &dyn Any, _: OverlayScreenDescriptor) {}

    fn ui_context(&self) -> &dyn Any {
        self
    }

    fn end_frame_and_render(&mut self, state: &mut dyn Any) -> Result<(), OverlayError> {
        let state = state
            .downcast_mut::<EguiFrameRenderState>()
            .expect("the render system's own state");
        assert!(
            state.graphics_context.try_lock().is_ok(),
            "the overlay takes the context's lock itself"
        );
        self.drawn_on = (state.width_px, state.height_px);
        self.views = state
            .retargets
            .drain(..)
            .map(|(id, view)| (id, (view.texture().width(), view.texture().height())))
            .collect();
        if self.refuses {
            return Err(OverlayError("refused".to_owned()));
        }
        Ok(())
    }

    fn wants_pointer_input(&self) -> bool {
        false
    }

    fn wants_keyboard_input(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Runs `body` on a stage of its own, or logs why it cannot.
fn on_a_hidden_window(test: &str, body: impl FnOnce(&mut Stage)) {
    let _turn = exclusive_gpu();
    // A process has one event loop: a second test of the same process skips.
    let event_loop = match EventLoop::builder().with_any_thread(true).build() {
        Ok(event_loop) => event_loop,
        Err(e) => return log::warn!("{test}: no event loop ({e}), skipped"),
    };
    let mut once = Once(Some(|event_loop: &ActiveEventLoop| {
        let window = WinitWindowBuilder::new()
            .with_dimensions(320, 200)
            .with_visible(false)
            .build(event_loop);
        let window = match window {
            Ok(window) => window,
            Err(e) => return log::warn!("{test}: no window ({e}), skipped"),
        };
        let mut system = WgpuRenderSystem::new();
        if let Err(e) = system.init(&window) {
            return log::warn!("{test}: no renderer ({e}), skipped");
        }
        if let Err(e) = system.begin_frame() {
            return log::warn!("{test}: a hidden window gives no frame ({e}), skipped");
        }
        system.end_frame().expect("the first frame ends");
        let mut stage = Stage {
            system,
            window,
            event_loop,
        };
        body(&mut stage);
    }));
    event_loop.run_app(&mut once).expect("the loop runs");
}

// ─── The window's frames ────────────────────────────────────────────────────

/// **A frame is drawn into the window's surface and its depth**, both of the surface's size.
#[test]
fn a_frame_is_drawn_into_the_surface_and_its_depth() {
    on_a_hidden_window("a_frame_is_drawn_into_the_surface_and_its_depth", |stage| {
        let size = stage.window.inner_size();

        let targets = stage.begin();

        let depth = targets.depth.expect("the window has a depth");
        assert_eq!((targets.size.width, targets.size.height), size);
        assert_eq!(stage.size_of(targets.color), Some(size));
        assert_eq!(stage.size_of(depth), Some(size));
        assert_eq!(targets.depth_format, Some(TextureFormat::Depth32Float));
    });
}

/// **A frame's view goes with the next frame**: however many run, the device knows one.
#[test]
fn a_frames_view_is_unregistered_by_the_next_frame() {
    on_a_hidden_window("a_frames_view_is_unregistered_by_the_next_frame", |stage| {
        let known = stage.known();
        let first = stage.begin().color;
        stage.system.end_frame().expect("it ends");
        assert!(stage.size_of(first).is_some(), "presenting leaves the view");

        for _ in 0..5 {
            stage.run_frame();
        }

        assert_eq!(stage.size_of(first), None);
        assert_eq!(stage.known(), known);
    });
}

/// **The surface and its depth follow the window's size**, the previous depth destroyed.
#[test]
fn the_surface_and_its_depth_follow_the_window() {
    on_a_hidden_window("the_surface_and_its_depth_follow_the_window", |stage| {
        let known = stage.known();
        let window = stage.window.winit_window();
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(400, 300));
        let size = stage.window.inner_size();
        assert_ne!(size, (320, 200), "the window took another size");

        stage.system.resize(size.0, size.1);
        stage.system.resize(0, size.1);
        let targets = stage.begin();

        assert_eq!((targets.size.width, targets.size.height), size);
        assert_eq!(stage.size_of(targets.color), Some(size));
        assert_eq!(
            targets.depth.and_then(|depth| stage.size_of(depth)),
            Some(size)
        );
        assert_eq!(stage.device().get_surface_size(), size);
        assert_eq!(stage.known(), known);
    });
}

/// **While a resize settles a frame keeps the size of its image**, which the overlay covers too.
#[test]
fn a_frame_has_the_size_of_its_image_while_a_resize_settles() {
    on_a_hidden_window(
        "a_frame_has_the_size_of_its_image_while_a_resize_settles",
        |stage| {
            let size = stage.window.inner_size();
            let mut overlay = Handed::default();
            stage.begin();

            stage.system.resize(size.0 + 40, size.1 + 40);
            stage.system.render_overlay(&mut overlay, SCREEN).unwrap();
            stage.system.end_frame().expect("it ends");
            stage.begin();
            stage.system.end_frame().expect("it ends");
            stage.system.resize(size.0, size.1);
            let targets = stage.begin();

            assert_eq!(overlay.drawn_on, size);
            let drawn = (targets.size.width, targets.size.height);
            assert_eq!(stage.size_of(targets.color), Some(drawn));
        },
    );
}

/// **A frame counts once it ends**, not when it begins.
#[test]
fn a_frame_counts_once_it_ends() {
    on_a_hidden_window("a_frame_counts_once_it_ends", |stage| {
        assert_eq!(stage.run_frame(), 2, "the stage ran one");

        stage.begin();
        assert_eq!(stage.system.get_last_frame_stats().frame_number, 2);

        assert_eq!(stage.system.end_frame().expect("it ends").frame_number, 3);
        assert_eq!(stage.system.get_last_frame_stats().frame_number, 3);
    });
}

/// **The GPU's reading names the frame it timed**, read back three frames later.
#[test]
fn a_gpu_reading_names_the_frame_it_timed() {
    on_a_hidden_window("a_gpu_reading_names_the_frame_it_timed", |stage| {
        let mut ages = Vec::new();
        for _ in 0..20 {
            stage.begin();
            stage.system.time_on_gpu(&mut || {});
            let stats = stage.system.end_frame().expect("it ends");
            ages.extend((stats.gpu_frame).map(|read| stats.frame_number - read.frame));
        }

        // A reading the clock gives no duration for is dropped, the one before
        // it kept: some are older, none is younger.
        match ages.iter().min() {
            Some(youngest) => assert_eq!(*youngest, 3, "{ages:?}"),
            None => log::warn!("the device times nothing, skipped"),
        }
    });
}

/// **A shut down system unregisters its frame's view** and begins no frame.
#[test]
fn shutting_down_unregisters_the_frames_view() {
    on_a_hidden_window("shutting_down_unregisters_the_frames_view", |stage| {
        let device = stage.device();
        let color = stage.begin().color;
        stage.system.end_frame().expect("it ends");

        stage.system.shutdown();

        assert!(device.get_wgpu_texture_view(&color).is_none());
        assert!(matches!(
            stage.system.begin_frame(),
            Err(RenderError::NotInitialized)
        ));
    });
}

/// **A system shut down within a frame gives its image back first**: the surface outlives it.
#[test]
fn a_device_lost_within_a_frame_shuts_down_cleanly() {
    on_a_hidden_window("a_device_lost_within_a_frame_shuts_down_cleanly", |stage| {
        stage.begin();
        let gc = (stage.system.graphics_context_shared.as_ref()).expect("initialized");
        gc.lock().expect("sound").health.mark_device_lost();
        let ended = stage.system.end_frame();
        assert!(matches!(ended, Err(RenderError::DeviceLost)));

        stage.system.shutdown();

        assert!(stage.system.swapchain.frame().is_none());
    });
}

/// **A system dropped within a frame gives its image back first**, as one shut down does.
#[test]
fn a_system_dropped_within_a_frame_gives_its_image_back() {
    on_a_hidden_window(
        "a_system_dropped_within_a_frame_gives_its_image_back",
        |stage| {
            stage.begin();

            drop(std::mem::take(&mut stage.system));
        },
    );
}

/// **A frame never ended is given up by the next one**, even when the surface changes size.
#[test]
fn a_frame_never_ended_is_given_up_by_the_next_one() {
    on_a_hidden_window("a_frame_never_ended_is_given_up_by_the_next_one", |stage| {
        let known = stage.known();
        for (width, height) in [(400, 300), (360, 240)] {
            stage.begin();
            let window = stage.window.winit_window();
            let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(width, height));
            let size = stage.window.inner_size();
            stage.system.resize(size.0, size.1);

            let started = Instant::now();
            while stage.device().get_surface_size() != size {
                assert!(started.elapsed().as_secs() < 10, "the resize settles");
                stage.begin();
            }

            let targets = stage.begin();
            assert_eq!(stage.size_of(targets.color), Some(size));
        }
        assert_eq!(stage.known(), known);
        assert_eq!(stage.run_frame(), 2, "only a frame that ends counts");
    });
}

/// **Shutting down leaves neither target on the device**, which its other holders may keep.
#[test]
fn shutting_down_leaves_neither_target_on_the_device() {
    on_a_hidden_window(
        "shutting_down_leaves_neither_target_on_the_device",
        |stage| {
            let device = stage.device();
            stage.create_viewport((64, 48));
            stage.begin();

            stage.system.shutdown();

            let known = device.with_registry(|r| (r.texture_views.len(), r.textures.len()));
            assert_eq!(known.expect("the registry is sound"), (0, 0));
        },
    );
}

// ─── The viewport's frames ──────────────────────────────────────────────────

/// **A frame for the viewport is drawn into its target**, and refused before there is one.
#[test]
fn a_viewport_frame_is_drawn_into_its_target() {
    on_a_hidden_window("a_viewport_frame_is_drawn_into_its_target", |stage| {
        stage.system.set_render_to_viewport(true);
        assert!(matches!(
            stage.system.begin_frame(),
            Err(RenderError::Internal(_))
        ));
        stage.system.end_frame().expect("the image goes back");
        stage.create_viewport((64, 48));

        let targets = stage.begin();

        assert_eq!((targets.size.width, targets.size.height), (64, 48));
        assert_eq!(stage.size_of(targets.color), Some((64, 48)));
        let depth = targets.depth.expect("the viewport has a depth");
        assert_eq!(stage.size_of(depth), Some((64, 48)));
        assert_eq!(targets.color_format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(targets.depth_format, Some(TextureFormat::Depth32Float));
    });
}

/// **A frame takes the size its panel asked for before it is drawn**, within the device's limits.
#[test]
fn a_viewport_frame_takes_the_size_its_panel_asked_for() {
    on_a_hidden_window(
        "a_viewport_frame_takes_the_size_its_panel_asked_for",
        |stage| {
            stage.create_viewport((64, 48));
            stage.system.set_render_to_viewport(true);
            let known = stage.known();
            let max = stage.system.max_target_side();

            stage.system.request_viewport_size(max + 1, 0);
            let targets = stage.begin();

            assert_eq!((targets.size.width, targets.size.height), (max, 1));
            assert_eq!(stage.size_of(targets.color), Some((max, 1)));
            assert_eq!(stage.known(), known);
        },
    );
}

/// **egui is handed a rebuilt viewport until it takes it**, once, on the surface it draws on.
#[test]
fn egui_is_handed_a_rebuilt_viewport_until_it_takes_it() {
    on_a_hidden_window(
        "egui_is_handed_a_rebuilt_viewport_until_it_takes_it",
        |stage| {
            let shown = stage.create_viewport((64, 48));
            let mut overlay = Handed::default();
            stage.begin();
            stage.system.render_overlay(&mut overlay, SCREEN).unwrap();
            assert_eq!(overlay.views, [], "egui shows it as created");
            assert_eq!(overlay.drawn_on, stage.window.inner_size());
            stage.system.end_frame().expect("it ends");
            stage.system.request_viewport_size(90, 30);
            stage.begin();

            overlay.refuses = true;
            let refused = stage.system.render_overlay(&mut overlay, SCREEN);
            assert!(matches!(refused, Err(RenderError::RenderingFailed(_))));
            assert_eq!(overlay.views, [(shown, (90, 30))]);

            overlay.refuses = false;
            stage.system.render_overlay(&mut overlay, SCREEN).unwrap();
            assert_eq!(overlay.views, [(shown, (90, 30))], "handed over again");
            stage.system.render_overlay(&mut overlay, SCREEN).unwrap();
            assert_eq!(overlay.views, [], "it has it");
        },
    );
}

/// **A system initialized again has no viewport** until it is created again, on the new device.
#[test]
fn a_system_initialized_again_has_no_viewport() {
    on_a_hidden_window("a_system_initialized_again_has_no_viewport", |stage| {
        stage.create_viewport((64, 48));
        stage.system.set_render_to_viewport(true);
        stage.begin();
        stage.system.shutdown();

        stage.system.init(&stage.window).expect("it starts again");

        assert_eq!(stage.system.viewport_size(), (0, 0));
        assert!(matches!(
            stage.system.begin_frame(),
            Err(RenderError::Internal(_))
        ));
        stage.create_viewport((90, 30));
        let targets = stage.begin();
        assert_eq!(stage.size_of(targets.color), Some((90, 30)));
    });
}

/// **A viewport is created at a size the device can render**, whatever size is asked.
#[test]
fn a_viewport_is_created_at_a_size_the_device_can_render() {
    on_a_hidden_window(
        "a_viewport_is_created_at_a_size_the_device_can_render",
        |stage| {
            let max = stage.system.max_target_side();
            for (asked, made) in [((0, 0), (1, 1)), ((max + 1, 4), (max, 4))] {
                stage.create_viewport(asked);

                assert_eq!(stage.system.viewport_size(), made);
                let (color, depth) = stage.system.viewport.view_ids().expect("it is built");
                assert_eq!(stage.size_of(color), Some(made));
                assert_eq!(stage.size_of(depth), Some(made));
            }
        },
    );
}

/// Without a frame begun there is nothing to draw an overlay on.
#[test]
fn an_overlay_needs_a_frame() {
    on_a_hidden_window("an_overlay_needs_a_frame", |stage| {
        let drawn = stage.system.render_overlay(&mut Handed::default(), SCREEN);

        assert!(matches!(drawn, Err(RenderError::NotInitialized)));
    });
}
