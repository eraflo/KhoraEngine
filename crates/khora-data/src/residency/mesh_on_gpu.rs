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

//! `MeshOnGpu`: a CPU mesh as vertex and index buffers, kept under its uuid in
//! the `AssetStore`'s `Assets<GpuMesh>` the render lanes read, run by the
//! residency runner.

use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh};
use khora_core::renderer::api::resource::{BufferDescriptor, BufferUsage, IndexFormat};
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::Runtime;

use super::{Copies, MadeOffFrame};
use crate::gpu::{Gpu, GpuReach};

/// A mesh, as GPU buffers.
pub struct MeshOnGpu;

impl Residency for MeshOnGpu {
    const NAME: &'static str = "gpu_mesh_sync";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Mesh;
    type Resident = GpuMesh;
    type Form = ();
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        runtime
            .look_up::<Arc<dyn GraphicsDevice>>()
            .map(|device| &**device)
    }

    fn make(
        _uuid: AssetUUID,
        mesh: &Mesh,
        _form: (),
        device: &mut &dyn GraphicsDevice,
    ) -> Result<GpuMesh, ResidencyError> {
        let refused = |what: &str, error: &dyn std::fmt::Debug| {
            ResidencyError::refused(
                Self::NAME,
                format!("the device refused the {what}: {error:?}"),
            )
        };
        let vertex_data = mesh.create_vertex_buffer();
        let vertex_buffer = device
            .create_buffer_with_data(
                &BufferDescriptor {
                    label: Some("Mesh Vertex Buffer".into()),
                    size: vertex_data.len() as u64,
                    usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
                    mapped_at_creation: false,
                },
                &vertex_data,
            )
            .map_err(|e| refused("vertex buffer", &e))?;

        // An unindexed mesh still binds an index buffer: an empty one.
        let indexed = match &mesh.indices {
            Some(indices) => {
                let index_data: &[u8] = bytemuck::cast_slice(indices);
                device
                    .create_buffer_with_data(
                        &BufferDescriptor {
                            label: Some("Mesh Index Buffer".into()),
                            size: index_data.len() as u64,
                            usage: BufferUsage::INDEX | BufferUsage::COPY_DST,
                            mapped_at_creation: false,
                        },
                        index_data,
                    )
                    .map(|buffer| (buffer, indices.len() as u32))
            }
            None => device
                .create_buffer(&BufferDescriptor {
                    label: Some("Empty Index Buffer".into()),
                    size: 0,
                    usage: BufferUsage::INDEX,
                    mapped_at_creation: false,
                })
                .map(|buffer| (buffer, 0)),
        };
        let (index_buffer, index_count) = match indexed {
            Ok(indexed) => indexed,
            Err(e) => {
                // Nothing holds the vertex buffer yet: give it back.
                if let Err(release) = device.destroy_buffer(vertex_buffer) {
                    log::warn!(
                        "{}: releasing a vertex buffer failed: {release:?}",
                        Self::NAME
                    );
                }
                return Err(refused("index buffer", &e));
            }
        };

        Ok(GpuMesh {
            vertex_buffer,
            index_buffer,
            index_count,
            index_format: IndexFormat::Uint32,
            primitive_topology: mesh.primitive_type,
        })
    }

    fn release(mesh: &GpuMesh, device: &mut &dyn GraphicsDevice) {
        for buffer in [mesh.vertex_buffer, mesh.index_buffer] {
            if let Err(e) = device.destroy_buffer(buffer) {
                log::warn!("{}: releasing a mesh buffer failed: {e:?}", Self::NAME);
            }
        }
    }
}

impl MadeOffFrame for MeshOnGpu {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> &'a dyn GraphicsDevice {
        reach.device
    }
}

crate::register_residency!(MeshOnGpu, wanted = Named, off_frame = Gpu);
