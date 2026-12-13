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

//! [`Refusals`]: the copies of a residency the device refused.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use khora_core::asset::AssetUUID;
use khora_core::residency::ResidencyError;
use khora_core::sync::LockExt;

/// The copies of a residency whose last make the device refused: tried again
/// on the next run, each refusal logged once.
#[derive(Default)]
pub(crate) struct Refusals {
    /// The copies whose last make the device refused, until one lands.
    pub(crate) failing: Mutex<HashSet<AssetUUID>>,
    /// The source generation each refused copy was last logged for.
    pub(crate) logged: Mutex<HashMap<AssetUUID, u64>>,
}

impl Refusals {
    /// Logs `refusal` of the copy of `uuid` made from the source generation
    /// `source`, unless it was logged for that generation already.
    pub(crate) fn log_once(&self, uuid: AssetUUID, source: u64, refusal: &ResidencyError) {
        if self.logged.lock_recovered().insert(uuid, source) != Some(source) {
            log::error!("{refusal}");
        }
    }
}
