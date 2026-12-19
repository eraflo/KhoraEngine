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

//! Test doubles shared by the GPU projection, upload and eviction tests.

pub(crate) mod device;
mod encoder;
pub(crate) mod pipelines;

use khora_core::time::SharedTime;
use khora_core::Runtime;

use crate::assets::LivenessConfig;

/// Gives `runtime` a clock and a liveness under which a copy nothing names is
/// freed by the first maintenance that sees it unnamed: no floor of runs, no sleep.
pub(crate) fn free_unnamed_at_once(runtime: &mut Runtime) {
    runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 16,
    });
    runtime.resources.insert(SharedTime::default());
}
