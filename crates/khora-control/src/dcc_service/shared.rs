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

//! What the DCC's service and its decision thread both hold.

use super::recording::Recording;
use crate::agent_registry::AgentRegistry;
use crate::budget_channel::BudgetChannel;
use crate::dcc_context::DccContext;
use crate::gorna::Policies;
use khora_core::agent::gorna::{DecisionWatch, EpochRecord, ProfileRow};
use khora_core::platform::HardwareMonitor;
use khora_core::sync::{LockExt, RwLockExt};
use khora_data::ecs::layout::LayoutRecommendation;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

/// The state [`DccService`](super::DccService) and its decision thread share,
/// each part under a lock of its own.
#[derive(Default)]
pub(super) struct Shared {
    pub(super) running: AtomicBool,
    pub(super) context: Arc<RwLock<DccContext>>,
    pub(super) registry: Arc<Mutex<AgentRegistry>>,
    /// The scheduler's channel.
    ///
    /// Connected before or after the thread starts, it carries the next allocation.
    pub(super) budget_channel: RwLock<Option<BudgetChannel>>,
    /// The developer's modes and hints, written from any thread, read each tick.
    pub(super) policies: RwLock<Policies>,
    /// The latest layout recommendation per component, from access telemetry.
    ///
    /// Advice only: the DCC never repacks.
    pub(super) layout_recommendations: RwLock<HashMap<String, LayoutRecommendation>>,
    /// The decisions journaled while the DCC records them.
    pub(super) recording: RwLock<Recording>,
    /// The rows a profile seeds the cost book with, taken by the thread when it starts.
    pub(super) seeded_costs: RwLock<Vec<ProfileRow>>,
    /// What the cost book has learnt, published by the thread each tick.
    pub(super) learnt_costs: RwLock<Vec<ProfileRow>>,
    /// The last decision, published after each live round and each replayed epoch.
    pub(super) decision_watch: DecisionWatch,
    /// The recorded epochs a replay still lends, oldest first; none while none runs.
    ///
    /// While some are left, the DCC lends one a tick instead of asking for offers.
    /// The lock is held from taking an epoch to publishing it, so one filed or
    /// stopped meanwhile waits. Only the locks of the decision watch, of
    /// [`budget_channel`](Self::budget_channel) and of the channel in it are taken under it.
    pub(super) replay: Mutex<VecDeque<EpochRecord>>,
    /// The monitor the thread reads the hardware from.
    pub(super) hardware_monitor: RwLock<Option<Arc<dyn HardwareMonitor>>>,
}

impl Shared {
    /// Returns the scheduler's channel, if one is connected.
    pub(super) fn channel(&self) -> Option<BudgetChannel> {
        self.budget_channel.read_recovered().clone()
    }

    /// Returns whether a replay still has an epoch to lend.
    pub(super) fn is_replaying(&self) -> bool {
        !self.replay.lock_recovered().is_empty()
    }
}
