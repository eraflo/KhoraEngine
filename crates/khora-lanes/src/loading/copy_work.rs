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

//! The device copies: one unit per copy a residency filed.

use std::sync::Arc;
use std::time::Duration;

use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::CopyTarget;
use khora_data::assets::AssetStore;
use khora_data::residency::{CopyRequest, MadeCopy, ResidencyRegistration};
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;

/// What one device copy is priced at before any is measured: a mesh of a few
/// megabytes, written to the device.
const COPY_COST: Duration = Duration::from_millis(1);

/// The device copies filed, the store their sources are read from, and the device they are made on.
#[derive(LaneInputs)]
pub struct CopyInputs<'f> {
    /// The copies filed since the last run.
    #[take]
    pub copies: Vec<CopyRequest>,
    /// The store holding the copies' sources; none in a runtime without assets.
    #[resource]
    pub store: Option<&'f AssetStore>,
    /// The device the copies are made on; none in a runtime without a GPU.
    #[resource]
    pub device: Option<&'f Arc<dyn GraphicsDevice>>,
}

/// One copy per request made, each under the lease of its source's generation.
#[derive(LaneOutputs, Default)]
pub struct CopyOutputs {
    /// The copies made, or the refusals of their makes.
    #[staged]
    pub made: Leases<MadeCopy>,
}

/// Making the device copies filed, in filing order, after the decodes.
pub struct CopyWork;

impl Work for CopyWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "copies";
    const AFTER: &'static [&'static str] = &["decodes"];
    type Inputs<'f> = CopyInputs<'f>;
    type Outputs = CopyOutputs;

    fn units(inputs: &CopyInputs<'_>) -> Vec<Duration> {
        if inputs.store.is_none() || inputs.device.is_none() {
            // Nothing to make them on: they wait in their mailbox.
            return Vec::new();
        }
        vec![COPY_COST; inputs.copies.len()]
    }

    fn run(count: usize, inputs: &mut CopyInputs<'_>, outputs: &mut CopyOutputs) {
        let (Some(store), Some(device)) = (inputs.store, inputs.device) else {
            return;
        };
        let target = CopyTarget { device: &**device };
        let count = count.min(inputs.copies.len());
        let copies: Vec<_> = inputs.copies.drain(..count).collect();
        for request in copies {
            let Some(registration) = ResidencyRegistration::named(request.residency) else {
                log::warn!(
                    "a copy was filed for `{}`, which no residency is named",
                    request.residency
                );
                continue;
            };
            let (made, lease) = (registration.make_off_frame)(store, &target, request);
            outputs.made.push(vec![made], lease);
        }
    }
}

khora_core::register_work!(CopyWork);

// Filed by the residency runner; held while the family is off.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<CopyRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
