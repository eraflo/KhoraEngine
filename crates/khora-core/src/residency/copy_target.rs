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

//! [`CopyTarget`]: what a residency makes a copy on off the frame.

use crate::renderer::GraphicsDevice;

/// What a copy made off the frame is made on: the device, and nothing the frame locks.
#[derive(Clone, Copy)]
pub struct CopyTarget<'a> {
    /// The graphics device.
    pub device: &'a dyn GraphicsDevice,
}
