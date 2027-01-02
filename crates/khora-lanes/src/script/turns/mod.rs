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

//! One instance's turn: what runs in it, and when the next is due.

pub(super) mod advance;
pub(super) mod carry;
pub(super) mod critical_turns;
pub(super) mod fixed_step;
pub(super) mod hooks;
pub(super) mod instance_turn;
pub(super) mod invocation;
pub(super) mod outcome;
pub(super) mod owed;
pub(super) mod park;
pub(super) mod rate;
pub(super) mod state_update;
pub(super) mod turn;
pub(super) mod turn_cost;
