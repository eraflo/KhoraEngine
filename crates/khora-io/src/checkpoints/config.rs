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

//! How many checkpoints a game may lay over one another.

/// How a game's checkpoints are kept: a runtime resource, read when the engine boots.
///
/// An app gives its own in `EngineApp::provide`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckpointConfig {
    /// How many may be laid at once; past it, one more is refused.
    pub max_laid: usize,
}

impl Default for CheckpointConfig {
    fn default() -> Self {
        Self { max_laid: 8 }
    }
}
