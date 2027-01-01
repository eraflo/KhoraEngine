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

//! The catalog of what loaded scripts declare, and the demand of what they
//! read, are wired for every application: the bootstrap inserts them beside
//! the reload channel, so the script lane and the hot-reload pump have
//! somewhere to announce what scripts read, and the script flow somewhere to
//! read it.

use std::sync::Arc;

use crate::rig::{boot, resource, App};
use khora_sdk::khora_core::projection::Interest;
use khora_sdk::khora_core::script::{ScriptCatalog, ScriptReads};
use khora_sdk::Runtime;

/// **The bootstrap inserts the catalog**, declaring nothing until a module is
/// loaded.
#[test]
fn the_bootstrap_inserts_the_script_catalog() {
    let engine = boot(App::idle(), Runtime::new());

    let catalog = resource::<Arc<ScriptCatalog>>(engine.runtime());
    assert!(
        catalog.declared().is_empty(),
        "nothing is loaded, nothing declared"
    );
}

/// **The bootstrap inserts the demand on the script flow**, wanting nothing
/// until a program that reads something is loaded.
#[test]
fn the_bootstrap_inserts_the_demand_on_the_script_flow() {
    let engine = boot(App::idle(), Runtime::new());

    let reads = resource::<Arc<Interest<ScriptReads>>>(engine.runtime());
    assert!(reads.wanted().is_empty(), "nothing is loaded, nothing read");
}
