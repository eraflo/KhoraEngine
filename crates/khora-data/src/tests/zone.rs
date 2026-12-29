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

//! The zones the tests name by a number.

use khora_core::ecs::ZoneId;

/// Returns the zone of number `n`: zones are in the order of their numbers.
pub(crate) fn zone(n: u64) -> ZoneId {
    serde_json::from_value(n.into()).expect("a zone is written as its number")
}
