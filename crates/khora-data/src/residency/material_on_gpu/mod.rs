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

//! The material residency, `gpu_material_sync`: each material of the asset
//! store uploaded (uniforms, PBR textures, the group-2 bind group) under its
//! uuid, with no fallback for what is missing.
//!
//! The residency and its run over the arrivals sit here; the build of one GPU
//! material in `projector`, and what a build made, given back unless it
//! succeeds, in `uploads`.

mod projector;
mod uploads;

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetHandle, AssetUUID, Material};
use khora_core::lane::OutputDeck;
use khora_core::renderer::api::material::GpuMaterial;
use khora_core::renderer::api::resource::{
    AddressMode, CpuTexture, FilterMode, MipmapFilterMode, SamplerDescriptor, SamplerId,
};
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use crate::assets::{ArrivalKind, ArrivalsRead, Assets};
use crate::ecs::{AssetRef, Changed, SystemContext, Tick, World};
use crate::gpu::{AssetEviction, MadeCopies, MaterialWaits};
use crate::{AssetStore, ProjectionRegistry};
use projector::{material_textures_ready, MaterialProjector};

/// The material residency's name: its `DataSystem`'s, and the reader it reads
/// the material and texture stores' arrivals as.
const GPU_MATERIAL_SYNC: &str = "gpu_material_sync";

fn gpu_material_sync_system(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    let Some(proj) = runtime.resources.get::<ProjectionRegistry>() else {
        return;
    };
    let Some(device) = runtime.backends.get::<Arc<dyn GraphicsDevice>>() else {
        return;
    };
    // The per-variant group-2 material layout is owned by the PipelineSystem
    // backend, so each GpuMaterial's bind group shares the exact layout the
    // lit pipeline binds for that material's variant.
    let Some(pipeline_system) = runtime.resources.get::<Arc<dyn PipelineSystem>>() else {
        return;
    };
    let eviction = runtime
        .resources
        .get::<Arc<Mutex<AssetEviction>>>()
        .map(|eviction| &**eviction);
    proj.sync_materials(
        world,
        ctx.since,
        device.as_ref(),
        pipeline_system.as_ref(),
        eviction,
    );
}

crate::register_residency!(
    name = GPU_MATERIAL_SYNC,
    run = gpu_material_sync_system,
    after = ["gpu_mesh_sync"],
    observes = [AssetRef<Box<dyn Material>>],
);

impl ProjectionRegistry {
    /// Makes every material that arrived in the asset store resident under its uuid.
    ///
    /// A material that landed or was replaced is made (again) on the GPU, and
    /// one gone from the store leaves it. One whose textures are not all
    /// decoded waits, and is made when the last of them lands; a texture that
    /// arrives as another copy, or goes, makes every resident material built
    /// from it again. A material a `AssetRef<Box<dyn Material>>` changed since `since` names,
    /// held in the store but not on the GPU, is made again. When the arrivals
    /// were lost (a resync), the residency restores the truth: it makes
    /// resident every material a `AssetRef<Box<dyn Material>>` names that the store holds,
    /// brings every resident one in line with the store and its textures,
    /// forgets what left the store, and makes nothing else. A replaced or gone
    /// GPU copy is handed to `eviction` to free after this frame's render
    /// (dropped unfreed without one); one the device refuses, the material
    /// sampler included, is tried again on the next call. A material whose
    /// GPU copy is gone, freed by the eviction or retired, lets go of the
    /// texture copies it was built from. A material's [`ShaderVariantKey`] is
    /// exactly the maps it declares, and its bind group is built against the
    /// layout the lit pipeline binds for that variant. Attaches nothing to any
    /// entity.
    ///
    /// [`ShaderVariantKey`]: khora_core::renderer::api::shader::ShaderVariantKey
    pub fn sync_materials(
        &self,
        world: &World,
        since: Tick,
        device: &dyn GraphicsDevice,
        pipeline_system: &dyn PipelineSystem,
        eviction: Option<&Mutex<AssetEviction>>,
    ) {
        let cpu = self.store.store::<Box<dyn Material>>();
        let gpu = self.store.store::<GpuMaterial>();
        let textures = self.store.store::<CpuTexture>();
        let mut made = self.materials.lock_recovered();
        let mut waits = self.material_waits.lock_recovered();

        // Every uuid whose CPU copy may differ from its GPU copy.
        let mut arrived = made.take_refused();
        let read = cpu.read_recovered().arrivals(GPU_MATERIAL_SYNC);
        match read {
            ArrivalsRead::Since(arrivals) => {
                arrived.extend(arrivals.iter().map(|arrival| arrival.uuid));
            }
            ArrivalsRead::Resync => {
                let cpu = cpu.read_recovered();
                arrived.extend(
                    world
                        .query::<&AssetRef<Box<dyn Material>>>()
                        .map(AssetRef::<Box<dyn Material>>::uuid)
                        .filter(|uuid| cpu.contains(uuid)),
                );
                arrived.extend(gpu.read_recovered().keys());
                let gone: Vec<AssetUUID> = made
                    .every_known()
                    .chain(waits.every_known())
                    .filter(|uuid| !cpu.contains(uuid))
                    .collect();
                arrived.extend(gone);
            }
        }
        // A texture that arrived wakes the materials naming it: a waiting one
        // is made, a resident one made again if a texture it was built from
        // differs from the store's copy, or is gone.
        let read = textures.read_recovered().arrivals(GPU_MATERIAL_SYNC);
        let named_textures: HashSet<AssetUUID> = match read {
            ArrivalsRead::Since(arrivals) => arrivals
                .iter()
                .flat_map(|arrival| waits.naming(&arrival.uuid))
                .collect(),
            ArrivalsRead::Resync => waits.every_linked().collect(),
        };
        {
            let textures = textures.read_recovered();
            for material in named_textures {
                let wakes = waits.is_waiting(&material)
                    || (gpu.read_recovered().contains(&material)
                        && waits.textures_changed(&material, &textures));
                if wakes {
                    made.forget(&material);
                    arrived.insert(material);
                }
            }
        }
        // A reference named again after its GPU copy was evicted.
        let named: HashSet<AssetUUID> = world
            .query::<(
                &AssetRef<Box<dyn Material>>,
                Changed<AssetRef<Box<dyn Material>>>,
            )>()
            .since(since)
            .map(|(material, _)| material.uuid())
            .filter(|uuid| !arrived.contains(uuid))
            .collect();
        for uuid in named {
            let held = cpu.read_recovered().contains(&uuid);
            if held && !gpu.read_recovered().contains(&uuid) && !waits.is_waiting(&uuid) {
                arrived.insert(uuid);
            }
        }
        if !arrived.is_empty() {
            match self.sampler(device) {
                None => {
                    for uuid in arrived {
                        made.refuse(uuid);
                    }
                }
                Some(sampler) => {
                    let projector = MaterialProjector {
                        device,
                        pipeline_system,
                        sampler,
                    };
                    let mut sync = MaterialSync {
                        store: &self.store,
                        eviction,
                        made: &mut made,
                        waits: &mut waits,
                    };
                    for uuid in arrived {
                        let source = cpu.read_recovered().get(&uuid).cloned();
                        sync.reconcile(uuid, source, &projector, &textures.read_recovered());
                    }
                }
            }
        }

        // A GPU copy gone and not made again (the eviction freed it, or this
        // run retired it) lets go of the texture copies it was built from.
        // Its links stay: a material named again is made again.
        let read = gpu.read_recovered().arrivals(GPU_MATERIAL_SYNC);
        let gone: Vec<AssetUUID> = match read {
            ArrivalsRead::Since(arrivals) => arrivals
                .iter()
                .filter(|arrival| arrival.kind == ArrivalKind::Gone)
                .map(|arrival| arrival.uuid)
                .collect(),
            ArrivalsRead::Resync => waits.every_built().collect(),
        };
        let resident = gpu.read_recovered();
        for uuid in gone {
            if !resident.contains(&uuid) {
                waits.release_built_from(&uuid);
            }
        }
    }

    /// Returns the shared material sampler, creating it on first call; `None`,
    /// logged, while the device refuses it.
    fn sampler(&self, device: &dyn GraphicsDevice) -> Option<SamplerId> {
        if let Some(s) = self.sampler.get() {
            return Some(*s);
        }
        let created = device.create_sampler(&SamplerDescriptor {
            label: Some(Cow::Borrowed("khora_material_sampler")),
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            address_mode_w: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: 100.0,
            compare: None,
            anisotropy_clamp: 1,
            border_color: None,
        });
        let sampler = match created {
            Ok(sampler) => sampler,
            Err(e) => {
                log::error!("No material sampler, so no material is uploaded: {e}");
                return None;
            }
        };
        let _ = self.sampler.set(sampler);
        Some(*self.sampler.get().unwrap_or(&sampler))
    }
}

/// One run of the material residency over the uuids that arrived.
struct MaterialSync<'a> {
    store: &'a AssetStore,
    eviction: Option<&'a Mutex<AssetEviction>>,
    made: &'a mut MadeCopies<Box<dyn Material>>,
    waits: &'a mut MaterialWaits,
}

impl MaterialSync<'_> {
    /// Brings the GPU copy of `uuid` in line with `source`, its CPU copy.
    ///
    /// No CPU copy retires the GPU copy. A copy whose textures are not all
    /// decoded retires it too and waits; a copy the device refuses keeps the
    /// last good one and is tried again on the next run.
    fn reconcile(
        &mut self,
        uuid: AssetUUID,
        source: Option<AssetHandle<Box<dyn Material>>>,
        projector: &MaterialProjector<'_>,
        textures: &Assets<CpuTexture>,
    ) {
        let gpu = self.store.store::<GpuMaterial>();
        let Some(source) = source else {
            self.retire(&uuid);
            self.made.drop_uuid(&uuid);
            self.waits.forget(&uuid);
            return;
        };
        if self.made.is_made_from(&uuid, &source) && gpu.read_recovered().contains(&uuid) {
            return;
        }
        let material: &dyn Material = &**source;
        self.waits.link(uuid, material.textures());
        if !material_textures_ready(material, textures) {
            self.retire(&uuid);
            self.made.forget(&uuid);
            self.waits.wait(uuid);
            return;
        }
        self.waits.stop_waiting(&uuid);
        match projector.build_gpu_material(material, textures) {
            Some(resident) => {
                self.retire(&uuid);
                gpu.write_recovered()
                    .insert(uuid, AssetHandle::new(resident));
                self.made.made(uuid, source);
                self.waits.built(uuid, textures);
            }
            // The projector logged why.
            None => self.made.refuse(uuid),
        }
    }

    /// Takes the GPU material of `uuid` out of the store, handed to the eviction to free.
    fn retire(&self, uuid: &AssetUUID) {
        match self.eviction {
            Some(eviction) => eviction.lock_recovered().retire_material(self.store, uuid),
            None => {
                self.store
                    .store::<GpuMaterial>()
                    .write_recovered()
                    .remove(uuid);
            }
        }
    }
}

#[cfg(test)]
mod tests;
