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

//! The runtime the script agent runs against, and the Views its lane reads on the bus.
//!
//! The lane reads three Views: the script flow's, the reservations' and the
//! stamp catalog's. A frame here publishes all three, the last two at what
//! an empty world publishes when a test gives none.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_agents::lane_agent::LaneAgent;
use khora_core::agent::gorna::StrategyId;
use khora_core::ecs::EntityReserver;
use khora_core::lane::LaneBus;
use khora_core::Runtime;
use khora_data::flow::{ReservationView, ScriptView, StampCatalogView};
use khora_lanes::script::ScriptRuntime;

use crate::protocol::pin_with;

/// The scripting world as the engine registers it.
pub type SharedScripts = Arc<Mutex<ScriptRuntime>>;

/// Pins `agent` to the whole level, lending it `time_limit` on every device.
pub fn grant(agent: &mut LaneAgent, time_limit: Duration) {
    pin_with(agent, StrategyId::Balanced, time_limit);
}

/// A runtime holding `scripts` as the engine registers the scripting world.
pub fn runtime_with(scripts: &SharedScripts) -> Runtime {
    let mut runtime = Runtime::new();
    runtime.services.insert(Arc::clone(scripts));
    runtime
}

// ─── The Views ──────────────────────────────────────────────────────────────

/// The reservations an empty world publishes.
pub fn fresh_reservations() -> ReservationView {
    ReservationView {
        reserver: Arc::new(EntityReserver::new()),
    }
}

/// The catalog a runtime without one publishes.
pub fn no_stamps() -> StampCatalogView {
    StampCatalogView { stamps: None }
}

/// Publishes `view` on `bus`, and the reservations and the stamp catalog an
/// empty world publishes when the bus holds none yet.
pub fn publish_script_views(bus: &mut LaneBus, view: ScriptView) {
    bus.publish(view);
    if bus.get::<ReservationView>().is_none() {
        bus.publish(fresh_reservations());
    }
    if bus.get::<StampCatalogView>().is_none() {
        bus.publish(no_stamps());
    }
}

/// A bus holding `view` and the other Views the lane reads.
pub fn bus_with(view: ScriptView) -> LaneBus {
    let mut bus = LaneBus::new();
    publish_script_views(&mut bus, view);
    bus
}
