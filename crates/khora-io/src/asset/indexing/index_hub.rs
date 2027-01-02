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

//! Projects indexed off the frame by the `loading` family, landed at a frame's boundary.
//!
//! See the book: concepts/the-frame.md, "Startup, once".

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetIndexing, IndexKind, IndexRequest, IndexTicket, IndexedAssets};
use khora_core::event::{Channel, WhenFull};
use khora_core::lane::Lease;
use khora_core::sync::LockExt;
use khora_core::util::panics::caught;
use khora_core::Runtime;

use crate::tickets::TicketBoard;

/// What an index filed off the frame came to: landed, or why not.
pub type IndexOutcome = Result<(), String>;

/// How many indexes may wait to be built; past it, an index filed fails at once.
const INDEX_BACKLOG: usize = 64;

/// The project indexes in flight: the requests filed, and the outcomes landed, by ticket.
///
/// It is the runtime's [`AssetIndexing`]; the `asset_index_intake` `DataSystem`
/// lands each index. Its locks are leaves.
pub struct IndexHub {
    requests: Channel<IndexRequest>,
    tickets: Arc<TicketBoard<IndexTicket, (), IndexOutcome>>,
    /// The run's refusals and the open project's trust, which indexing reads files through.
    ///
    /// `None` until both are installed: a test's index reads files as a
    /// trusted project's, its refusals kept in memory.
    through: Mutex<Option<ReadThrough>>,
}

impl IndexHub {
    fn new() -> Self {
        Self {
            requests: Channel::bounded(INDEX_BACKLOG, WhenFull::Reject),
            tickets: Arc::new(TicketBoard::new(IndexTicket)),
            through: Mutex::new(None),
        }
    }

    /// Files the project at `project_root` to be indexed for `kind`; returns its ticket.
    ///
    /// An `Open` supersedes the project: every index filed before it and still in
    /// flight lands an error at once, and its result is turned down at the boundary.
    pub fn file(&self, project_root: impl Into<PathBuf>, kind: IndexKind) -> IndexTicket {
        let ticket = match kind {
            IndexKind::Open => self
                .tickets
                .take_up_alone((), || Err("superseded by another project".to_owned())),
            IndexKind::Reindex => self.tickets.take_up(()),
        };
        let request = IndexRequest {
            ticket,
            project_root: project_root.into(),
            kind,
        };
        self.tickets.send(ticket, &self.requests, request, || {
            Err(format!(
                "{INDEX_BACKLOG} indexes already wait to be built; this one was refused"
            ))
        });
        ticket
    }

    /// Takes the outcome of the index filed as `ticket`; `None` while in flight, and once taken.
    pub fn take_outcome(&self, ticket: IndexTicket) -> Option<IndexOutcome> {
        self.tickets.take_outcome(ticket)
    }

    /// Returns whether the index filed as `ticket` is still in flight.
    pub fn is_pending(&self, ticket: IndexTicket) -> bool {
        self.tickets.is_pending(ticket)
    }

    /// Builds each later project index through a guard reporting to `refusals`.
    ///
    /// The guard is at the open project's trust, `trust` read at each index.
    pub fn read_through(
        &self,
        refusals: Arc<crate::trust::Refusals>,
        trust: Arc<crate::trust::ProjectTrustState>,
    ) {
        let mut through = self.through.lock_recovered();
        *through = Some((refusals, trust));
    }

    /// Files `outcome` under `ticket`: the index landed.
    ///
    /// A ticket superseded by an `Open` meanwhile keeps the outcome it landed with.
    pub(crate) fn land(&self, ticket: IndexTicket, outcome: IndexOutcome) {
        self.tickets.land(ticket, outcome);
    }
}

impl AssetIndexing for IndexHub {
    fn index_leased(&self, request: &IndexRequest) -> (IndexedAssets, Option<Lease>) {
        // An `Open` filed since took it out of flight: it is turned down at the boundary.
        let (tickets, ticket) = (Arc::clone(&self.tickets), request.ticket);
        let lease = Lease::new(move || tickets.is_pending(ticket));
        // A walk or a lister that panics fails this index alone.
        let through = self.through.lock_recovered().clone();
        let index = caught(|| build_index(&request.project_root, through))
            .unwrap_or_else(|why| Err(format!("indexing the project panicked: {why}")));
        let indexed = IndexedAssets {
            ticket: request.ticket,
            kind: request.kind,
            project_root: request.project_root.clone(),
            index,
        };
        (indexed, Some(lease))
    }
}

/// Installs one [`IndexHub`] in `runtime`, unless one is there.
///
/// It is installed as the request channel and the [`AssetIndexing`] the `loading`
/// family reads, and as `Arc<IndexHub>` for the hosts that file indexes.
pub fn install_indexing(runtime: &mut Runtime) {
    if runtime.resources.get::<Arc<IndexHub>>().is_some() {
        return;
    }
    let hub = Arc::new(IndexHub::new());
    // Installed after the run's refusals, it reads through them at once;
    // installed before, the refusals' install hands them over.
    let refusals = runtime.resources.get::<Arc<crate::trust::Refusals>>();
    let trust = runtime
        .resources
        .get::<Arc<crate::trust::ProjectTrustState>>();
    if let (Some(refusals), Some(trust)) = (refusals, trust) {
        hub.read_through(Arc::clone(refusals), Arc::clone(trust));
    }
    runtime.resources.insert(hub.requests.clone());
    let indexing: Arc<dyn AssetIndexing> = Arc::clone(&hub) as Arc<dyn AssetIndexing>;
    runtime.resources.insert(indexing);
    runtime.resources.insert(hub);
}

/// The run's refusals and the trust of the project open.
type ReadThrough = (
    Arc<crate::trust::Refusals>,
    Arc<crate::trust::ProjectTrustState>,
);

/// Builds the index of `<project_root>/assets/`, ids from the project's registry.
///
/// The files it looks into, the registry included, are read `through` guards
/// at the open project's trust; without one, as a trusted project's, their
/// refusals kept in memory. A registry refused or unreadable is reported, and
/// every asset indexed under its path's identity.
fn build_index(
    project_root: &std::path::Path,
    through: Option<ReadThrough>,
) -> Result<Vec<u8>, String> {
    use crate::trust::{FileGuard, Refusals, Trust};

    let guard_of = |root: &std::path::Path| match &through {
        Some((refusals, trust)) => FileGuard::for_project(root, trust, Arc::clone(refusals)),
        None => FileGuard::new(root, Trust::Project, Refusals::detached()),
    };
    let registry = crate::asset::AssetIdRegistry::load_or_unread(&guard_of(project_root));
    let guard = guard_of(&project_root.join("assets"));
    crate::asset::IndexBuilder::new(guard)
        .with_registry(&registry)
        .build_index_bytes()
        .map_err(|error| format!("{error:#}"))
}
