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

//! A renderer that runs a frame headless, and the frame context it needs.

use std::sync::{Arc, Mutex};

use khora_sdk::khora_core::math::Extent2D;
use khora_sdk::khora_core::platform::window::KhoraWindow;
use khora_sdk::khora_core::renderer::api::device::{GraphicsAdapterInfo, RenderStats};
use khora_sdk::khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_sdk::khora_core::renderer::error::RenderError;
use khora_sdk::khora_core::renderer::traits::FrameTargets;
use khora_sdk::khora_core::renderer::GraphicsDevice;
use khora_sdk::khora_core::telemetry::ResourceMonitor;
use khora_sdk::khora_core::Runtime;

/// A renderer drawing into a `size` colour target.
#[derive(Debug)]
pub struct RecordingRenderer {
    size: Extent2D,
    /// The colour attachment's format.
    color_format: TextureFormat,
    /// The depth attachment and its format, when the target has one.
    depth: Option<(TextureViewId, TextureFormat)>,
    stats: RenderStats,
}

impl RecordingRenderer {
    /// A renderer into a `width`×`height` target.
    pub fn into_target(width: u32, height: u32) -> Self {
        Self {
            size: Extent2D { width, height },
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth: None,
            stats: RenderStats::default(),
        }
    }

    /// The same renderer, its colour attachment in `color_format` and its
    /// depth attachment `depth`, as `(view, format)`.
    pub fn with_formats(
        mut self,
        color_format: TextureFormat,
        depth: Option<(TextureViewId, TextureFormat)>,
    ) -> Self {
        self.color_format = color_format;
        self.depth = depth;
        self
    }
}

impl khora_sdk::RenderSystem for RecordingRenderer {
    fn init(
        &mut self,
        _window: &dyn KhoraWindow,
    ) -> Result<Vec<Arc<dyn ResourceMonitor>>, RenderError> {
        Ok(Vec::new())
    }
    fn resize(&mut self, width: u32, height: u32) {
        self.size = Extent2D { width, height };
    }
    fn get_last_frame_stats(&self) -> &RenderStats {
        &self.stats
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        false
    }
    fn get_adapter_info(&self) -> Option<GraphicsAdapterInfo> {
        None
    }
    fn graphics_device(&self) -> Arc<dyn GraphicsDevice> {
        unimplemented!("the engine reaches the device through the backends")
    }
    fn begin_frame(&mut self) -> Result<FrameTargets, RenderError> {
        Ok(FrameTargets {
            color: TextureViewId(1),
            depth: self.depth.map(|(view, _)| view),
            size: self.size,
            color_format: self.color_format,
            depth_format: self.depth.map(|(_, format)| format),
        })
    }
    fn end_frame(&mut self) -> Result<RenderStats, RenderError> {
        Ok(RenderStats::default())
    }
    fn shutdown(&mut self) {}
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Installs `renderer` the way the engine reaches it: an
/// `Arc<Mutex<Box<dyn RenderSystem>>>` among the backends.
pub fn install_renderer(runtime: &mut Runtime, renderer: RecordingRenderer) {
    let renderer: Arc<Mutex<Box<dyn khora_sdk::RenderSystem>>> =
        Arc::new(Mutex::new(Box::new(renderer)));
    runtime.backends.insert(renderer);
}

/// A frame context among the runtime's resources, as the windowing driver
/// inserts it.
pub fn insert_frame_context(runtime: &mut Runtime) {
    let context = Arc::new(khora_sdk::khora_core::renderer::api::frame::FrameContext::new());
    runtime.resources.insert(context);
}
