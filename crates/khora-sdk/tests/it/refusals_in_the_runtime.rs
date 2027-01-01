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

//! The files the engine refuses, reached by a tool through the runtime: the
//! loaders the editor and the runtime build report to them, and what they
//! report shows with the project's other problems.

use std::path::PathBuf;
use std::sync::Arc;

use crate::rig::{boot, problems, resource, App, Scratch};
use khora_io::trust::{Refusals, SecurityReason, SecurityRefusal, Trust, TrustLayer};
use khora_sdk::khora_core::problems::{ProblemSeverity, ProblemSource};
use khora_sdk::Runtime;

/// **The engine puts the refusals in the runtime.** After the bootstrap, the
/// runtime's resources hold the `Refusals`, and a refusal reported through
/// them shows in the runtime's `Problems` under `Security`, as an error.
#[test]
fn the_engine_puts_the_refusals_in_the_runtime() {
    let engine = boot(App::idle(), Runtime::new());

    let refusals = resource::<Arc<Refusals>>(engine.runtime());
    let problems = problems(engine.runtime());
    assert!(problems.of_source(&ProblemSource::Security).is_empty());

    refusals.refuse(
        SecurityRefusal {
            path: PathBuf::from("assets/../../secret.png"),
            trust: Trust::Project,
            layer: TrustLayer::File,
            reason: SecurityReason::Escape,
        },
        None,
    );

    let reported = problems.of_source(&ProblemSource::Security);
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert_eq!(reported[0].severity, ProblemSeverity::Error);
}

/// **The engine's index hub reads through the run's refusals.** The engine
/// installs its index hub, then the run's refusals: the second ties them.
/// Booted over a runtime whose project open is restricted, an `Open` of a
/// project holding a material one byte over the strict text cap — filed with
/// the engine's hub and indexed through its `AssetIndexing`, as the
/// `loading` family does — reports the material to the run's refusals,
/// refused for its size at the restricted trust.
#[test]
fn the_engines_index_hub_reads_through_the_runs_refusals() {
    use khora_io::trust::{ProjectTrust, ProjectTrustState};
    use khora_sdk::khora_core::asset::{AssetIndexing, IndexKind, IndexRequest};
    use khora_sdk::khora_core::event::Channel;
    use khora_sdk::IndexHub;

    let project = Scratch::new("refusals");
    let material = "materials/big.kmat";
    project.write(material, "");
    std::fs::File::create(project.assets().join(material))
        .and_then(|file| file.set_len((16 << 20) + 1))
        .expect("the oversized material is made");

    let mut runtime = Runtime::new();
    runtime
        .resources
        .insert(Arc::new(ProjectTrustState::new(ProjectTrust::Restricted)));
    let engine = boot(App::idle(), runtime);
    let runtime = engine.runtime();
    let refusals = resource::<Arc<Refusals>>(runtime);
    let hub = resource::<Arc<IndexHub>>(runtime);
    let requests = resource::<Channel<IndexRequest>>(runtime);
    let indexing = resource::<Arc<dyn AssetIndexing>>(runtime);

    let ticket = hub.file(project.root(), IndexKind::Open);
    let request = requests
        .drain()
        .into_iter()
        .find(|request| request.ticket == ticket)
        .expect("the open is on the family's channel");
    indexing
        .index_leased(&request)
        .0
        .index
        .expect("the project indexes");

    assert!(
        refusals.quarantined().iter().any(|refusal| {
            refusal.path.ends_with("big.kmat")
                && refusal.trust == Trust::Restricted
                && matches!(refusal.reason, SecurityReason::TooLarge { .. })
        }),
        "the material is refused in the run's refusals: {:?}",
        refusals.quarantined()
    );
}
