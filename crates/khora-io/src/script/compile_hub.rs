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

//! Script mounts compiled off the frame, filed by ticket and landed at a
//! frame's boundary.
//!
//! See the book: concepts/the-frame.md, "Startup, once".

use std::path::{Path, PathBuf};
use std::sync::Arc;

use khora_core::event::Channel;
use khora_core::lane::Reserve;
use khora_core::Runtime;
use khora_script::toolchain::ScriptCompiler;

use crate::tickets::TicketBoard;

pub use khora_script::toolchain::{CompileDone, CompileRequest, CompileTicket};

/// What a compile filed by ticket came to: how many modules compiled, or why
/// it did not land.
pub type CompileTicketOutcome = Result<usize, String>;

/// The script compiles filed by ticket: the requests sent, and the outcomes
/// landed, by ticket.
pub struct CompileHub {
    requests: Channel<CompileRequest>,
    /// Each with the root it compiles.
    tickets: TicketBoard<CompileTicket, PathBuf, CompileTicketOutcome>,
}

impl CompileHub {
    /// Creates a hub filing its requests on `requests`, the channel the `loading` family takes.
    pub fn new(requests: Channel<CompileRequest>) -> Self {
        Self {
            requests,
            tickets: TicketBoard::new(CompileTicket),
        }
    }

    /// Files `modules` of the assets root `root` to be compiled off the frame,
    /// and returns the ticket its outcome lands under.
    ///
    /// A request the channel cannot take lands an error at once; none waiting
    /// is dropped for it.
    pub fn file(
        &self,
        root: impl Into<PathBuf>,
        modules: impl IntoIterator<Item = String>,
    ) -> CompileTicket {
        let mut request = CompileRequest::new(root, modules);
        let ticket = self.tickets.take_up(request.root.clone());
        request.tickets.insert(ticket);
        self.tickets.send(ticket, &self.requests, request, || {
            Err("too many compiles already wait; this one was refused".to_owned())
        });
        ticket
    }

    /// Takes the outcome of the compile filed as `ticket`, once it landed:
    /// `None` while it is in flight, and once taken.
    pub fn take_outcome(&self, ticket: CompileTicket) -> Option<CompileTicketOutcome> {
        self.tickets.take_outcome(ticket)
    }

    /// Returns whether the compile filed as `ticket` is still in flight.
    pub fn is_pending(&self, ticket: CompileTicket) -> bool {
        self.tickets.is_pending(ticket)
    }

    /// Lands `Err("unmounted")` for every ticket of `root` still in flight.
    ///
    /// Call before dropping the root's requests on an unmount.
    pub fn withdraw(&self, root: &Path) {
        let mut tickets = self.tickets.lock();
        tickets.withdraw(|of| of == root, || Err("unmounted".to_owned()));
    }

    /// Files `outcome` under `ticket`, whose compile landed.
    ///
    /// A ticket withdrawn meanwhile keeps the outcome it landed with.
    pub(crate) fn land(&self, ticket: CompileTicket, outcome: CompileTicketOutcome) {
        self.tickets.land(ticket, outcome);
    }
}

/// Compiles at once every request waiting on `runtime`'s channel, stages the
/// results and lands their tickets.
///
/// The boot calls it for mounts filed before it, so a game's `setup` finds
/// what its scripts declare.
pub fn compile_filed_now(runtime: &Runtime) {
    let (Some(requests), Some(compiler), Some(reserve)) = (
        runtime.resources.get::<Channel<CompileRequest>>(),
        runtime.resources.get::<Arc<dyn ScriptCompiler>>(),
        runtime.resources.get::<Reserve>(),
    ) else {
        return;
    };
    let hub = runtime.resources.get::<Arc<CompileHub>>();
    // One compile per root, its requests merged, in the order the roots were
    // first filed.
    let mut by_root: Vec<CompileRequest> = Vec::new();
    for request in requests.drain() {
        match by_root
            .iter_mut()
            .find(|merged| merged.root == request.root)
        {
            Some(merged) => {
                merged.modules.extend(request.modules);
                merged.tickets.extend(request.tickets);
            }
            None => by_root.push(request),
        }
    }
    for request in by_root {
        let compiled = compiler.compile(&request);
        let outcome = Ok(compiled.programs());
        // Before any frame, no run is out: the host's staging lands at once.
        let mut staging = khora_core::lane::Staging::new();
        staging.stage(compiled.declarations);
        staging.stage(compiled.reloads);
        reserve.stage_from_host(staging);
        if let Some(hub) = hub {
            for ticket in &request.tickets {
                hub.land(*ticket, outcome.clone());
            }
        }
    }
}
