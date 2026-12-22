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

//! GPU data handles and descriptors.

pub mod buffer;
mod buffer_id;
mod camera_uniform_data;
mod index_format;
mod sampler_descriptor;
mod sampler_id;
pub mod texture;
pub mod texture_format;
mod texture_id;
mod texture_view_descriptor;
mod texture_view_id;
pub mod view;

pub use self::buffer::*;
pub use self::camera_uniform_data::CameraUniformData;
pub use self::texture::*;
pub use self::texture_format::{TextureColorSpace, TextureFormat};
pub use self::view::*;
