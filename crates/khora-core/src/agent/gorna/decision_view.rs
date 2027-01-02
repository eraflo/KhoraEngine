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

//! The DCC's last decision, as a tool reads it, and the handle it is
//! published through.

use std::sync::{Arc, RwLock};

use super::EpochDecision;
use crate::sync::RwLockExt;

/// The DCC's last decision, as a tool reads it: what was lent to whom, and why.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DecisionView {
    /// The decision.
    pub decision: EpochDecision,
    /// Whether it was replayed from a journal rather than decided live.
    pub replayed: bool,
}

/// A shared handle on the DCC's last decision: the DCC publishes, tools read.
#[derive(Debug, Clone, Default)]
pub struct DecisionWatch(Arc<RwLock<Option<DecisionView>>>);

impl DecisionWatch {
    /// Returns the last decision published, if one was.
    pub fn latest(&self) -> Option<DecisionView> {
        // A writer that panicked left a whole view or the one before: either
        // is a decision the DCC made, so a poisoned lock is still read.
        self.0.read_recovered().clone()
    }

    /// Publishes `view` as the last decision, for every clone of the handle.
    pub fn publish(&self, view: DecisionView) {
        *self.0.write_recovered() = Some(view);
    }
}
