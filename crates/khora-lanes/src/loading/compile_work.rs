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

//! The script compiles: one unit per script root, its waiting requests merged.

use std::sync::Arc;
use std::time::Duration;

use khora_core::lane::work::Work;
use khora_core::lane::Leases;
use khora_macros::{LaneInputs, LaneOutputs};
use khora_script::reload::ScriptReload;
use khora_script::toolchain::{
    CompileDone, CompileRequest, Recompiled, ScriptCompiler, ScriptDeclarations,
};

use super::LoadingFamily;
use khora_core::util::panics::caught;

/// What compiling one module costs on the host, about, before the runs
/// measure it: a parse, a check and an emit of a few hundred lines.
const MODULE_COST: Duration = Duration::from_millis(2);

/// The script compiles filed, and who compiles them.
#[derive(LaneInputs)]
pub struct CompileInputs<'f> {
    /// The script compiles filed since the last run.
    #[take]
    pub scripts: Vec<CompileRequest>,
    /// Who compiles the scripts.
    #[resource]
    pub compiler: &'f Arc<dyn ScriptCompiler>,
}

/// What each root's compile hands on, every output under the lease its
/// compile holds to.
#[derive(LaneOutputs, Default)]
pub struct CompileOutputs {
    /// The modules recompiled or withdrawn.
    #[staged]
    pub reloads: Leases<ScriptReload>,
    /// What the recompiled modules declare now.
    #[staged]
    pub declarations: Leases<ScriptDeclarations>,
    /// One per root compiled, carrying the tickets of every request merged
    /// into its compile.
    #[staged]
    pub compiled: Leases<CompileDone>,
}

/// Compiling the scripts filed: one compile per root, the roots in the order
/// each was first filed; a root is never split.
pub struct CompileWork;

impl Work for CompileWork {
    type Family = LoadingFamily;
    const NAME: &'static str = "compiles";
    const AFTER: &'static [&'static str] = &["follows"];
    type Inputs<'f> = CompileInputs<'f>;
    type Outputs = CompileOutputs;

    fn units(inputs: &CompileInputs<'_>) -> Vec<Duration> {
        roots(&inputs.scripts)
            .iter()
            .map(|requests| {
                let modules: usize = requests
                    .iter()
                    .map(|request| inputs.scripts[*request].modules.len())
                    .sum();
                MODULE_COST * u32::try_from(modules).unwrap_or(u32::MAX)
            })
            .collect()
    }

    fn run(count: usize, inputs: &mut CompileInputs<'_>, outputs: &mut CompileOutputs) {
        // One compile per root taken, its requests' modules merged, in the
        // order the roots were first filed; the requests of the roots left stay.
        let taken_roots: Vec<Vec<usize>> = roots(&inputs.scripts).into_iter().take(count).collect();
        let mut merged: Vec<CompileRequest> = Vec::with_capacity(taken_roots.len());
        let mut left = Vec::new();
        for (index, request) in std::mem::take(&mut inputs.scripts).into_iter().enumerate() {
            if !taken_roots.iter().any(|requests| requests.contains(&index)) {
                left.push(request);
                continue;
            }
            match merged.iter_mut().find(|kept| kept.root == request.root) {
                Some(kept) => {
                    kept.modules.extend(request.modules);
                    kept.tickets.extend(request.tickets);
                }
                None => merged.push(request),
            }
        }
        inputs.scripts = left;
        // Each root's outputs under its own lease: a root closed while the run
        // is out drops what was compiled for it, and only that.
        for request in &merged {
            // A compiler that panics fails this root alone: the loads taken
            // beside it are staged all the same.
            let (compiled, lease, outcome) =
                match caught(|| inputs.compiler.compile_leased(request)) {
                    Ok((compiled, lease)) => {
                        let programs = compiled.programs();
                        (compiled, lease, Ok(programs))
                    }
                    Err(why) => {
                        log::error!(
                            "compiling the scripts of {} panicked: {why}",
                            request.root.display()
                        );
                        let why = format!("compiling the scripts panicked: {why}");
                        (Recompiled::default(), None, Err(why))
                    }
                };
            // What the hosts waiting on this root are told, under the same
            // lease: a root unmounted meanwhile answers nothing — its unmount did.
            let done = CompileDone {
                root: request.root.clone(),
                tickets: request.tickets.clone(),
                outcome,
            };
            outputs.compiled.push(vec![done], lease.clone());
            outputs.reloads.push(compiled.reloads, lease.clone());
            outputs.declarations.push(compiled.declarations, lease);
        }
    }
}

/// Groups the script requests of each root, by index into `scripts`, the
/// roots in the order each was first filed.
fn roots(scripts: &[CompileRequest]) -> Vec<Vec<usize>> {
    let mut roots: Vec<Vec<usize>> = Vec::new();
    for (index, request) in scripts.iter().enumerate() {
        match roots
            .iter_mut()
            .find(|requests| scripts[requests[0]].root == request.root)
        {
            Some(requests) => requests.push(index),
            None => roots.push(vec![index]),
        }
    }
    roots
}

khora_core::register_work!(CompileWork);

// Filed by hosts and the hot-reload pump; held while the family is off.
khora_script::inventory::submit! {
    khora_core::event::Mailbox::of::<CompileRequest>(
        <LoadingFamily as khora_core::lane::family::LaneFamily>::AGENT,
        khora_core::event::Reader::Take,
        khora_core::event::BetweenSessions::Hold,
    )
}
