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

//! The strategic brain of the Khora Engine, responsible for the **\[C\]ontrol Plane**.
//!
//! This crate implements the core logic of the Symbiotic Adaptive Architecture (SAA).
//! It is designed to make high-level, strategic decisions based on telemetry data,
//! but it never performs real-time, performance-critical work itself.
//!
//! Its primary responsibilities include:
//!
//! - **The Dynamic Context Core (DCC):** A service that aggregates engine-wide
//!   telemetry (`khora_core::telemetry::TelemetryEvent`s, kept in its own
//!   `MetricStore`) to build a constantly updated situational
//!   model of the application's performance and state.
//!
//! - **Goal-Oriented Resource Negotiation & Allocation (GORNA):** The protocol
//!   and logic used by the DCC to analyze requests from `Agents` and to allocate
//!   resource budgets (e.g., CPU/GPU time) to them in order to meet high-level
//!   performance goals.
//!
//! - **Agent Registry:** Automatic registration and ordered iteration of all
//!   engine agents with priority-based execution ordering.
//!
//! This crate represents the "cold path" of the engine, operating at a lower
//! frequency and focusing on intelligent analysis rather than raw execution speed.

#![warn(missing_docs)]

pub mod agent_registry;
pub mod analysis;
pub mod budget_channel;
pub mod cost_model;
pub mod dcc_context;
pub mod dcc_service;
pub mod evaluation;
pub mod frame_target;
pub mod gorna;
pub mod governor;
pub mod held_agent;
pub mod metrics;
pub mod scheduler;
pub mod substrate;
pub mod worker_pool;

pub use agent_registry::AgentRegistry;
pub use analysis::AnalysisReport;
pub use dcc_context::{BatteryLevel, DccContext, HardwareState, ThermalStatus};
pub use dcc_service::{DccConfig, DccService};
pub use frame_target::{Cadence, FrameTarget};
pub use gorna::GornaArbitrator;
pub use held_agent::HeldAgent;
pub use scheduler::ExecutionScheduler;
