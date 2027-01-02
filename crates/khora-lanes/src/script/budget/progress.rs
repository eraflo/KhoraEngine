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

//! Where a behavior's instance has got to: the progress a turn advances and
//! hands back.

use crate::script::runtime::{Body, Pending};

pub(in crate::script) use crate::script::turns::invocation::Invocation;

/// Where an instance has got to — what a turn advances.
///
/// The frame lends it to the turn and writes it back whatever happened, so a
/// turn that stops early cannot lose a body part-way through.
pub(in crate::script) struct Progress {
    /// Whether it has announced itself through `OnSpawn`.
    pub(in crate::script) spawned: bool,
    /// The body part-way through, if there is one.
    pub(in crate::script) pending: Option<Pending>,
    /// Whether `OnLoad` is owed or part-way.
    pub(in crate::script) loading: bool,
    /// The body a load restored, waiting behind `OnLoad`.
    pub(in crate::script) after_load: Option<Pending>,
    /// The members of bodies an edit left nothing of, each owed
    /// `OnResumeFailed`, oldest first.
    pub(in crate::script) resume_failed: Vec<String>,
    /// A body this turn found running past the watchdog's first limit: its
    /// member and where it stands.
    pub(in crate::script) slow: Option<(String, String)>,
    /// The events this turn dropped, a payload their handler could not take:
    /// each event and why.
    pub(in crate::script) dropped: Vec<(String, String)>,
    /// The fixed steps this turn has yet to call `FixedUpdate` for, each the
    /// step it was taken at; what is left is owed to the next turn.
    pub(in crate::script) fixed_left: Vec<f32>,
    /// The time its `Update` is owed and not yet handed this turn; owed to the
    /// next turn when the turn stops before `Update`.
    pub(in crate::script) update_left: f32,
}

/// Marks `OnLoad` finished: the body the load restored is owed next.
pub(in crate::script) fn finish_load(progress: &mut Progress) {
    progress.loading = false;
    progress.pending = progress.after_load.take();
}

/// Marks a hook in front of a restored body finished or abandoned: that body
/// is owed next.
pub(in crate::script) fn finish_hook(progress: &mut Progress, body: &Body) {
    match body {
        Body::Load => finish_load(progress),
        Body::Spawn => {
            if let Some(restored) = progress.after_load.take() {
                progress.pending = Some(restored);
            }
        }
        Body::Sequence | Body::Update | Body::Timer { .. } => {}
    }
}
