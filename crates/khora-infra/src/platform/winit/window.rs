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

//! A `winit`-based implementation of the `KhoraWindow` trait.

use khora_core::platform::window::{KhoraWindow, KhoraWindowHandle};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use std::sync::Arc;
use winit::{
    dpi::LogicalSize,
    error::OsError,
    event_loop::ActiveEventLoop,
    window::{Icon, Window},
};

/// A desktop [`KhoraWindow`] over a `winit` window.
///
/// Cloning is cheap: clones share one window.
#[derive(Debug, Clone)]
pub struct WinitWindow {
    inner: Arc<Window>,
}

impl WinitWindow {
    /// Returns a reference to the raw `winit::window::Window`.
    pub fn winit_window(&self) -> &Window {
        &self.inner
    }

    /// Returns a shared handle to the window, for a subsystem that keeps one
    /// (an egui overlay calling `begin_frame` each tick).
    pub fn clone_winit_arc(&self) -> Arc<Window> {
        Arc::clone(&self.inner)
    }
}

impl HasWindowHandle for WinitWindow {
    /// Provides the raw window handle required by graphics backends.
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.inner.window_handle()
    }
}

impl HasDisplayHandle for WinitWindow {
    /// Provides the raw display handle required by graphics backends.
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.inner.display_handle()
    }
}

impl KhoraWindow for WinitWindow {
    /// Returns the physical dimensions (width, height) of the window's inner area.
    fn inner_size(&self) -> (u32, u32) {
        let size = self.inner.inner_size();
        (size.width, size.height)
    }

    /// Returns the display's scale factor, used for HiDPI rendering.
    fn scale_factor(&self) -> f64 {
        self.inner.scale_factor()
    }

    /// Returns the refresh rate, in Hz, of the monitor the window is on.
    ///
    /// Windows answers 0 or 1 Hz for a display at its hardware's default rate:
    /// neither names a rate.
    fn refresh_rate_hz(&self) -> Option<f32> {
        self.inner
            .current_monitor()?
            .refresh_rate_millihertz()
            .filter(|millihertz| *millihertz > 1_000)
            .map(|millihertz| millihertz as f32 / 1_000.0)
    }

    /// Requests that the window be redrawn.
    fn request_redraw(&self) {
        self.inner.request_redraw();
    }

    /// Clones a thread-safe, reference-counted handle to the window.
    fn clone_handle_arc(&self) -> KhoraWindowHandle {
        self.inner.clone()
    }

    /// Returns a stable, unique identifier for the window.
    fn id(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let mut hasher = DefaultHasher::new();
        self.inner.id().hash(&mut hasher);
        hasher.finish()
    }
}

/// A builder of [`WinitWindow`]s.
pub struct WinitWindowBuilder {
    title: String,
    width: u32,
    height: u32,
    icon: Option<Icon>,
    visible: bool,
}

impl WinitWindowBuilder {
    /// Creates a new `WinitWindowBuilder` with default settings.
    pub fn new() -> Self {
        Self {
            title: "Khora Engine".to_string(),
            width: 1024,
            height: 768,
            icon: None,
            visible: true,
        }
    }

    /// Sets the title of the window to be built.
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Sets the initial inner dimensions of the window to be built.
    pub fn with_dimensions(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Sets the window icon from raw RGBA data.
    pub fn with_icon_rgba(mut self, rgba: Vec<u8>, width: u32, height: u32) -> Self {
        match Icon::from_rgba(rgba, width, height) {
            Ok(icon) => self.icon = Some(icon),
            Err(e) => log::warn!("Failed to build window icon: {e}"),
        }
        self
    }

    /// Sets whether the window is shown as it is built.
    ///
    /// A window built hidden is shown later, once it has something to show.
    pub fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Builds the `WinitWindow` using the provided `winit` event loop.
    ///
    /// # Errors
    /// Returns an `OsError` if the underlying `winit` window creation fails.
    pub fn build(self, event_loop: &ActiveEventLoop) -> Result<WinitWindow, OsError> {
        log::info!(
            "Building window with title: '{}' and size: {}x{}",
            self.title,
            self.width,
            self.height
        );

        let window_attributes = Window::default_attributes()
            .with_title(self.title)
            .with_inner_size(LogicalSize::new(self.width, self.height))
            .with_window_icon(self.icon.clone())
            .with_visible(self.visible);
        // On Windows the window icon only sets `ICON_SMALL` (the title bar);
        // the taskbar and Alt+Tab read `ICON_BIG`.
        #[cfg(target_os = "windows")]
        let window_attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            window_attributes.with_taskbar_icon(self.icon)
        };

        let window = event_loop.create_window(window_attributes)?;

        log::info!("Winit window created successfully (id: {:?}).", window.id());
        Ok(WinitWindow {
            inner: Arc::new(window),
        })
    }
}

impl Default for WinitWindowBuilder {
    /// Creates a new `WinitWindowBuilder` with default settings.
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::WinitWindowBuilder;

    /// **A window opens shown unless the builder hides it.**
    #[test]
    fn with_visible_sets_whether_the_window_opens_shown() {
        assert!(WinitWindowBuilder::new().visible, "shown by default");
        assert!(!WinitWindowBuilder::new().with_visible(false).visible);
        assert!(
            WinitWindowBuilder::new()
                .with_visible(false)
                .with_visible(true)
                .visible
        );
    }
}
