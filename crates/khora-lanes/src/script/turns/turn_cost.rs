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

//! What an instance's turns cost.

/// The fuel an instance's turns took: its last whole one, and the one part-way through.
#[derive(Debug, Default)]
pub struct TurnCost {
    /// The fuel its last whole turn took, pieces cut across frames summed: what
    /// its next turn is priced at. `None` before its first whole turn.
    pub full_turn: Option<u64>,
    /// The fuel the turn part-way through has spent so far, across the
    /// frames it was cut over.
    pub piece_spent: u64,
}
