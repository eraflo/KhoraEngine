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

//! How a value merges when a game and its level both moved it: the rules a
//! component's field declares, and the types that carry their own.

mod best;
mod counter;
mod gauge;
mod merge_number;
mod merge_rule;
mod tolerated;

pub use best::Best;
pub use counter::Counter;
pub use gauge::Gauge;
pub use merge_number::MergeNumber;
pub use merge_rule::MergeRule;
pub use tolerated::Tolerated;
