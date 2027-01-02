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

//! What the `[Critical]` behaviors of a frame did.

/// The fuel the `[Critical]` behaviors spent, and which of them had none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CriticalTurns {
    /// Fuel the `[Critical]` behaviors spent this frame — the least the
    /// agent asks for, whatever the strategy.
    pub spent: u64,
    /// How many `[Critical]` instances this frame had no fuel for.
    pub deferred: usize,
    /// The `[Critical]` behaviours whose instances waited, by name, once each.
    pub deferred_behaviors: Vec<String>,
}
