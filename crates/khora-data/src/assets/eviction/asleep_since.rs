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

//! [`AsleepSince`]: when a copy nothing names fell asleep.

/// When a copy nothing names was first seen unnamed: the maintenance run and the real time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AsleepSince {
    /// The maintenance run it was first seen unnamed in.
    pub since_run: u64,
    /// The real time, in seconds (`Time::real_seconds`), it was first seen unnamed at.
    pub since_seconds: f64,
}
