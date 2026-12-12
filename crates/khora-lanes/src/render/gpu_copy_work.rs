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

//! The GPU copies: a kind of the `loading` family's work the render domain
//! registers, one unit per copy a residency made on the GPU filed, with the
//! dependents chained on it.

use std::sync::Arc;
use std::time::Duration;

use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_data::assets::AssetStore;
use khora_data::gpu::SharedSamplers;
use khora_data::gpu::{Gpu, GpuReach};
use khora_data::residency::{CopyRequest, MadeCopy};
use khora_macros::{LaneInputs, LaneOutputs};

use crate::loading::LoadingFamily;

/// What one GPU copy and its chain are estimated to cost, before the cost book learns it.
const GPU_COPY_COST: Duration = Duration::from_millis(1);

/// The GPU copies filed, the store their sources are read from, and the GPU reach they are made with.
#[derive(LaneInputs)]
pub struct GpuCopyInputs<'f> {
    /// The copies filed since the last run.
    #[take]
    pub copies: Vec<CopyRequest<Gpu>>,
    /// The store holding the copies' sources; none in a runtime without assets.
    #[resource]
    pub store: Option<&'f AssetStore>,
    /// The device the copies are made on; none in a runtime without a GPU.
    #[resource]
    pub device: Option<&'f Arc<dyn GraphicsDevice>>,
    /// The pipeline system the copies' layouts come from; none in a runtime without a GPU.
    #[resource]
    pub pipelines: Option<&'f Arc<dyn PipelineSystem>>,
    /// The samplers the copies share; none in a runtime without a GPU.
    #[resource]
    pub samplers: Option<&'f SharedSamplers>,
}

/// The copies of each pass, staged together under the lease of the filed copy's source.
#[derive(LaneOutputs, Default)]
pub struct GpuCopyOutputs {
    /// The copies made, or the refusals of their makes, one batch per pass.
    #[staged]
    pub made: Leases<MadeCopy>,
}

/// Making the GPU copies filed, in filing order, after the decodes, each by the make its request carries, then its chain.
pub struct GpuCopyWork;

impl Work for GpuCopyWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "gpu copies";
    const AFTER: &'static [&'static str] = &["decodes"];
    type Inputs<'f> = GpuCopyInputs<'f>;
    type Outputs = GpuCopyOutputs;

    fn units(inputs: &GpuCopyInputs<'_>) -> Vec<Duration> {
        if inputs.store.is_none() || reach(inputs).is_none() {
            // Nothing to make them on: they wait in their mailbox.
            return Vec::new();
        }
        vec![GPU_COPY_COST; inputs.copies.len()]
    }

    fn run(count: usize, inputs: &mut GpuCopyInputs<'_>, outputs: &mut GpuCopyOutputs) {
        let (Some(store), Some(reach)) = (inputs.store, reach(inputs)) else {
            return;
        };
        let count = count.min(inputs.copies.len());
        let copies: Vec<CopyRequest<Gpu>> = inputs.copies.drain(..count).collect();
        for request in copies {
            let (made, lease) = request.make(store, &reach);
            outputs.made.push(made, lease);
        }
    }
}

/// Returns what a GPU copy is made on, once the runtime holds all of it.
fn reach<'f>(inputs: &GpuCopyInputs<'f>) -> Option<GpuReach<'f>> {
    Some(GpuReach {
        device: &**inputs.device?,
        pipelines: &**inputs.pipelines?,
        samplers: inputs.samplers?,
    })
}

khora_core::register_work!(GpuCopyWork);

// Filed by the residency runner; held while the family is off.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<CopyRequest<Gpu>>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
