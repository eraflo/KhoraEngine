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

//! The camera block every drawing shader binds.

/// The GPU-side representation of camera uniform data.
///
/// This structure is designed to be directly uploaded to a uniform buffer.
/// The layout must match the uniform block declaration in the shader.
///
/// **Important:** WGSL has specific alignment requirements. Mat4 is aligned to 16 bytes,
/// and Vec3 needs padding to be treated as Vec4 in uniform buffers.
#[repr(C, align(16))]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniformData {
    /// The combined view-projection matrix (projection * view).
    pub view_projection: [[f32; 4]; 4],
    /// The camera's position in world space.
    /// Note: The fourth component is padding for alignment.
    pub camera_position: [f32; 4],
}

impl CameraUniformData {
    /// Returns the data as a byte slice suitable for uploading to a GPU buffer.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `CameraUniformData` is `#[repr(C)]` and `bytemuck::Pod`, so it
        // contains no padding-as-uninit bytes and every bit pattern is valid;
        // reading `size_of::<Self>()` bytes from `&self` is fully initialised and
        // in bounds. The returned slice borrows `self`, so it cannot outlive it.
        unsafe {
            std::slice::from_raw_parts(
                self as *const Self as *const u8,
                std::mem::size_of::<Self>(),
            )
        }
    }
}
