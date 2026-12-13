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

//! Residencies: meshes, textures, materials and UI images made usable by the GPU across frames.
//!
//! Each is a [`Residency`](khora_core::residency::Residency) registered with
//! [`register_residency!`](crate::register_residency).

mod image_on_gpu;
mod material_on_gpu;
mod mesh_on_gpu;
mod runner;
mod texture_on_gpu;

pub use image_on_gpu::{AtlasTarget, ImageOnGpu};
pub use material_on_gpu::{MaterialOnGpu, MaterialProjector};
pub use mesh_on_gpu::MeshOnGpu;
pub use runner::{
    named_since, run_residency, run_residency_off_frame, take_in_copies, ChainedRequests, Copies,
    CopyDevice, CopyPass, CopyRequest, LandedTickets, MadeCopy, MadeFrom, MadeOffFrame, MadeWith,
    PendingCopies, ResidencyCopies, ResidencyLedger, ResidencyRegistration, Ticket, Wanted,
    COPY_BACKLOG,
};
pub use texture_on_gpu::{GpuTexture, TextureForm, TextureOnGpu, TextureReach};

/// Registers a residency's `DataSystem`: at `PreExtract`, after the asset
/// reload and the resolver, so it sees this frame's copies of the assets.
///
/// The first form runs the residency `R` by the generic runner,
/// [`run_residency`], and registers its [`ResidencyRegistration`]: `wanted`
/// says which sources get a copy ([`Wanted`]), `after` names the residencies
/// its sources' dependencies are made by.
///
/// With `off_frame = D`, `R` is a [`MadeOffFrame`] on the device `D`, run by
/// [`run_residency_off_frame`]: its copies are made off the frame by the kind
/// of work `D`'s domain registers. `D`'s class must be `R`'s `DEVICE`, or the
/// build fails:
///
/// ```compile_fail,E0080
/// # use khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh};
/// # use khora_core::residency::{DeviceClass, Residency, ResidencyError};
/// # use khora_core::Runtime;
/// # use khora_data::gpu::{Gpu, GpuReach};
/// # use khora_data::residency::{Copies, MadeOffFrame};
/// struct MeshInHostMemory;
///
/// impl Residency for MeshInHostMemory {
///     const NAME: &'static str = "mesh_in_host_memory";
///     const DEVICE: DeviceClass = DeviceClass::Cpu;
///     type Source = Mesh;
///     type Resident = GpuMesh;
///     type Form = ();
///     type Target<'a> = ();
///     fn target(_runtime: &Runtime) -> Option<()> {
///         None
///     }
///     fn make(_mesh: &Mesh, _form: (), _target: &mut ()) -> Result<GpuMesh, ResidencyError> {
///         Err(ResidencyError::refused(Self::NAME, "a sketch"))
///     }
///     fn release(_copy: &GpuMesh, _target: &mut ()) {}
/// }
///
/// impl MadeOffFrame for MeshInHostMemory {
///     type Device = Gpu;
///     fn copy_target<'a>(_reach: &GpuReach<'a>, _copies: Copies<'a>) {}
/// }
///
/// // A residency of the host's memory, made on the GPU's channel: refused.
/// khora_data::register_residency!(MeshInHostMemory, wanted = Named, off_frame = Gpu);
/// ```
///
/// The second form registers a system written by hand; `observes` names the
/// components whose changes it reads with `Changed<T>` since its last run.
///
/// ```ignore
/// register_residency!(MeshOnGpu, wanted = Named, off_frame = Gpu);
/// register_residency!(Branch, wanted = Named, after = [Leaf::NAME]);
/// register_residency!(name = ImageOnGpu::NAME, run = image_on_gpu_system);
/// register_residency!(
///     name = "gpu_material_sync",
///     run = sync,
///     after = ["gpu_mesh_sync"],
///     observes = [AssetRef<Box<dyn Material>>],
/// );
/// ```
#[macro_export]
macro_rules! register_residency {
    (
        $residency:ty, wanted = $wanted:ident
        $(, after = [$($after:expr),* $(,)?])?
        , off_frame = $device:ty
        $(,)?
    ) => {
        const _: fn() = || {
            fn made_on<R: $crate::residency::MadeOffFrame<Device = $device>>() {}
            made_on::<$residency>();
        };
        const _: () = assert!(
            <$device as $crate::residency::CopyDevice>::CLASS as u8
                == <$residency as ::khora_core::residency::Residency>::DEVICE as u8,
            "a residency is made off the frame on a device of its own class",
        );
        inventory::submit! {
            $crate::ecs::DataSystemRegistration {
                name: <$residency as ::khora_core::residency::Residency>::NAME,
                phase: $crate::ecs::TickPhase::PreExtract,
                run: $crate::residency::run_residency_off_frame::<$residency>,
                order_hint: 0,
                runs_after: &["asset_reload", "asset_resolver" $($(, $after)*)?],
                observes: &[],
                role: $crate::ecs::Role::Upkeep,
            }
        }
        inventory::submit! {
            $crate::residency::ResidencyRegistration::of_off_frame::<$residency>(
                $crate::residency::Wanted::$wanted,
                &[$($($after),*)?],
            )
        }
    };
    (
        $residency:ty, wanted = $wanted:ident
        $(, after = [$($after:expr),* $(,)?])?
        $(,)?
    ) => {
        inventory::submit! {
            $crate::ecs::DataSystemRegistration {
                name: <$residency as ::khora_core::residency::Residency>::NAME,
                phase: $crate::ecs::TickPhase::PreExtract,
                run: $crate::residency::run_residency::<$residency>,
                order_hint: 0,
                runs_after: &["asset_reload", "asset_resolver" $($(, $after)*)?],
                observes: &[],
                role: $crate::ecs::Role::Upkeep,
            }
        }
        inventory::submit! {
            $crate::residency::ResidencyRegistration::of::<$residency>(
                $crate::residency::Wanted::$wanted,
                &[$($($after),*)?],
            )
        }
    };
    (
        name = $name:expr,
        run = $run:path
        $(, after = [$($after:expr),* $(,)?])?
        $(, observes = [$($observed:ty),* $(,)?])?
        $(,)?
    ) => {
        inventory::submit! {
            $crate::ecs::DataSystemRegistration {
                name: $name,
                phase: $crate::ecs::TickPhase::PreExtract,
                run: $run,
                order_hint: 0,
                runs_after: &["asset_reload", "asset_resolver" $($(, $after)*)?],
                observes: &[$($($crate::ecs::ComponentKey::of::<$observed>),*)?],
                role: $crate::ecs::Role::Upkeep,
            }
        }
    };
}

#[cfg(test)]
mod tests;
