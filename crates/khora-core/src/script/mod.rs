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

//! The contract between a script and the `World`.
//!
//! Scripting sits above every layer this crate defines, so nothing here knows
//! what a script *is*. What lives here is the boundary vocabulary: the effects a
//! script may request ([`WorldCommand`]), the values it may hand over
//! ([`ScriptValue`]), and where they queue until the engine applies them
//! ([`CommandBuffer`]).
//!
//! # Why a request rather than a write
//!
//! `RULES.md` §3 forbids a Lane from mutating the `World` — Lanes read Views, and
//! structural change belongs to the engine tick. A script does all the things
//! that rule forbids, so it does none of them directly: it queues a description
//! and the engine performs it where mutation is already legal.
//!
//! The constraint pays for itself. A lane that holds no `&mut World` runs on
//! the worker pool next to the others, which a lane holding one never could.
//! Deferring the writes is what buys the parallelism, not a tax on it.

pub mod batch;
pub mod buffer;
pub mod catalog;
pub mod command;
mod engine_event;
pub mod event;
pub mod field;
pub mod frozen;
mod language_types;
pub mod projection;
pub mod reads;
mod script_asset;
pub mod snapshot;
pub mod table;
pub mod value;
pub mod value_serde;
pub mod writeback;

pub use batch::{BatchShapeError, ColumnBatch};
pub use buffer::{CommandBuffer, Conflict};
pub use catalog::{CatalogData, ScriptCatalog};
pub use command::{ComponentName, WorldCommand, WriteTarget, WriteTargetRef};
pub use event::{
    engine_event_channel, EngineEvent, EventQueue, ScriptEvent, ENGINE_EVENTS, ENGINE_EVENT_BACKLOG,
};
pub use field::{ErgonType, FieldHints, FieldRange, FieldValueError, ScriptField};
pub use frozen::{FrozenFrame, FrozenLocal, FrozenMachine, FrozenValue, PendingBody};
pub use language_types::{is_language_type, BUILTIN_TYPES, ENGINE_TYPES};
pub use projection::{ColumnSnapshot, ComponentProjection, FrameComponents, ProjectedComponent};
pub use reads::ScriptReads;
pub use script_asset::{ScriptAsset, ASSET_KIND_NAME};
pub use snapshot::{
    InstanceLifecycle, PendingSequence, RecordedFault, ScriptSnapshot, TimerRemaining,
};
pub use value::ScriptValue;
pub use writeback::{BehaviorUpdate, BehaviorWriteback};

/// The scripting family: the agent that runs the scene's behaviors, and what
/// switches them on and off ([`Activation`](crate::agent::Activation)).
pub const SCRIPT: crate::agent::gorna::AgentId = crate::agent::gorna::AgentId::new("script");

#[cfg(test)]
mod tests;
