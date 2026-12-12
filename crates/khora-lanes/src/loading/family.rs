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

//! The `loading` family: what its lanes stage, and who negotiates for it.

use khora_core::agent::gorna::AgentId;
use khora_core::lane::family::{LaneFamily, Semantics};
use khora_core::lane::work::WorkOutputs;
use khora_macros::LaneOutputs;

/// The `loading` family's agent, by name.
pub const LOADING: AgentId = <LoadingFamily as LaneFamily>::AGENT;

/// The family whose lanes load scenes, scripts and assets off the frame.
pub struct LoadingFamily;

impl LaneFamily for LoadingFamily {
    const NAME: &'static str = "loading";
    const AGENT: AgentId = AgentId::new("loading");
    const SEMANTICS: Semantics = Semantics::Exact;
    type Outputs<'f> = LoadingOutputs;
}

/// What a load hands on, staged for a frame's boundary: every kind of work's
/// outputs, each landing reading its own by type.
#[derive(LaneOutputs)]
pub struct LoadingOutputs {
    /// Every kind of work's outputs, kinds in order.
    #[works]
    pub works: WorkOutputs<LoadingFamily>,
}
