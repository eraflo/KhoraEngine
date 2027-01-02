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

//! The asset decodes: one unit per asset.

use std::sync::Arc;
use std::time::Duration;

use khora_core::asset::{AssetDecoding, DecodeRequest, Decoded};
use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;
use khora_core::util::panics::caught;

/// What one decode is priced at before any is measured: a texture or a mesh
/// of a few megabytes.
const DECODE_COST: Duration = Duration::from_millis(4);

/// The asset decodes filed, and who decodes them.
#[derive(LaneInputs)]
pub struct DecodeInputs<'f> {
    /// The asset decodes filed since the last run.
    #[take]
    pub assets: Vec<DecodeRequest>,
    /// Who decodes the assets.
    #[resource]
    pub decoding: &'f Arc<dyn AssetDecoding>,
}

/// One result per asset decoded, each under the lease of its asset's generation.
#[derive(LaneOutputs, Default)]
pub struct DecodeOutputs {
    /// The assets decoded, or why not.
    #[staged]
    pub decoded: Leases<Decoded>,
}

/// Decoding the assets filed, in filing order, last of the family.
pub struct DecodeWork;

impl Work for DecodeWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "decodes";
    const AFTER: &'static [&'static str] = &["saves", "zone sheets"];
    type Inputs<'f> = DecodeInputs<'f>;
    type Outputs = DecodeOutputs;

    fn units(inputs: &DecodeInputs<'_>) -> Vec<Duration> {
        vec![DECODE_COST; inputs.assets.len()]
    }

    fn run(count: usize, inputs: &mut DecodeInputs<'_>, outputs: &mut DecodeOutputs) {
        // Each under its own asset's lease: an asset changed while the run is
        // out drops its own result, and only it.
        let count = count.min(inputs.assets.len());
        let assets: Vec<_> = inputs.assets.drain(..count).collect();
        for request in assets {
            // A decoder that panics fails this asset alone: its failure is
            // staged, like any decode that could not be done.
            let (decoded, lease) = caught(|| inputs.decoding.decode_leased(&request))
                .unwrap_or_else(|why| {
                    let decoded = Decoded {
                        uuid: request.uuid,
                        type_id: request.type_id,
                        value: Err(format!("decoding panicked: {why}")),
                        external_files: Vec::new(),
                    };
                    (decoded, None)
                });
            outputs.decoded.push(vec![decoded], lease);
        }
    }
}

khora_core::register_work!(DecodeWork);

// Filed by the asset service; held while the family is off.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<DecodeRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
