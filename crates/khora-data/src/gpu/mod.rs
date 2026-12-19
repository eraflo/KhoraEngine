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

//! What the GPU side of the asset store needs: the device copies are made off
//! the frame on [`Gpu`], released once nothing wants them ([`AssetEviction`]),
//! and the image-based lighting bakes ([`ibl`]).

mod copies;
pub mod eviction;
pub mod ibl;

pub use copies::{Gpu, GpuReach, SharedSamplers};
pub use eviction::{AssetEviction, LivenessConfig};
pub use ibl::{EnvironmentMap, IblBaker, IblSource};

#[cfg(test)]
pub(crate) mod tests;
