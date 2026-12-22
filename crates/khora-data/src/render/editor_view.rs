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

//! The view [`RenderFlow`] and [`ShadowFlow`] fall back to when no scene
//! camera is active, set by a tool that drives its own camera outside the ECS.
//!
//! [`RenderFlow`]: crate::flow::RenderFlow
//! [`ShadowFlow`]: crate::flow::ShadowFlow

use std::sync::{Arc, RwLock};

use khora_core::renderer::api::resource::ViewInfo;

use super::ExtractedView;

/// The view the flows fall back to when the world has no active camera.
///
/// A tool sets it before the frame runs; it is used only when the world
/// yields no view of its own. Clones share one override.
#[derive(Clone, Default)]
pub struct EditorViewportOverride(Arc<RwLock<Option<ExtractedView>>>);

impl EditorViewportOverride {
    /// Creates a new, empty override.
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the current override view (or clears it with `None`).
    pub fn set(&self, view: Option<ExtractedView>) {
        if let Ok(mut slot) = self.0.write() {
            *slot = view;
        }
    }

    /// Replaces the override with `camera`'s view (or clears it with `None`).
    pub fn set_camera(&self, camera: Option<ViewInfo>) {
        self.set(camera.map(|camera| ExtractedView {
            view_proj: camera.view_projection_matrix(),
            position: camera.camera_position,
        }));
    }

    /// Returns the current override view, if any.
    pub fn get(&self) -> Option<ExtractedView> {
        self.0.read().ok().and_then(|slot| slot.clone())
    }

    /// Clears the current override.
    pub fn clear(&self) {
        self.set(None);
    }
}
