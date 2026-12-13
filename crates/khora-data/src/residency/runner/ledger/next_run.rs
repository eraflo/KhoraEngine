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

//! [`NextRun`]: what the next run of a residency takes up beside the arrivals.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use khora_core::asset::AssetUUID;

/// What the next run of a residency takes up beside what landed: the copies
/// a dependent residency asked for, and those a reclaim left where they stood.
#[derive(Default)]
pub(crate) struct NextRun {
    /// The copies a dependent residency waits for, made on the next run.
    pub(crate) asked: Mutex<HashSet<AssetUUID>>,
    /// The copies a reclaim left where they stood, each with the generation of
    /// the copy left: carried on a later run.
    pub(crate) stranded: Mutex<HashMap<AssetUUID, u64>>,
}
