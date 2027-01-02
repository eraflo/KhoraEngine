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

//! The project indexes: one unit per project, read for its assets.

use std::sync::Arc;
use std::time::Duration;

use khora_core::asset::{AssetIndexing, IndexRequest, IndexedAssets};
use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_macros::{LaneInputs, LaneOutputs};

use super::LoadingFamily;
use khora_core::util::panics::caught;

/// What indexing one project is priced at before any is measured: a walk of
/// a few thousand files, the meshes among them read for their parts.
const INDEX_COST: Duration = Duration::from_millis(50);

/// The project indexes filed, and who indexes them.
#[derive(LaneInputs)]
pub struct IndexInputs<'f> {
    /// The project indexes filed since the last run.
    #[take]
    pub indexes: Vec<IndexRequest>,
    /// Who indexes the projects.
    #[resource]
    pub indexing: &'f Arc<dyn AssetIndexing>,
}

/// One index per project, each under the lease of its project staying the one open.
#[derive(LaneOutputs, Default)]
pub struct IndexOutputs {
    /// The projects indexed.
    #[staged]
    pub indexed: Leases<IndexedAssets>,
}

/// Indexing the projects filed: first of the family, since the scenes and
/// the assets are read through the index.
pub struct IndexWork;

impl Work for IndexWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "indexes";
    const AFTER: &'static [&'static str] = &[];
    type Inputs<'f> = IndexInputs<'f>;
    type Outputs = IndexOutputs;

    fn units(inputs: &IndexInputs<'_>) -> Vec<Duration> {
        vec![INDEX_COST; inputs.indexes.len()]
    }

    fn run(count: usize, inputs: &mut IndexInputs<'_>, outputs: &mut IndexOutputs) {
        // In filing order, each under its own lease: a project replaced while
        // the run is out drops its index, and only it.
        let count = count.min(inputs.indexes.len());
        let indexes: Vec<_> = inputs.indexes.drain(..count).collect();
        for request in indexes {
            let (indexed, lease) = caught(|| inputs.indexing.index_leased(&request))
                .unwrap_or_else(|why| {
                    let indexed = IndexedAssets {
                        ticket: request.ticket,
                        kind: request.kind,
                        project_root: request.project_root.clone(),
                        index: Err(format!("indexing the project panicked: {why}")),
                    };
                    (indexed, None)
                });
            outputs.indexed.push(vec![indexed], lease);
        }
    }
}

khora_core::register_work!(IndexWork);

// Filed by hosts opening a project; held while the family is off.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<IndexRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
