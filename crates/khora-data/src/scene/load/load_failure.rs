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

//! What a load that brought nothing in says.

use khora_core::asset::AssetUUID;

use crate::scene::record::LoadReport;

/// Why a load brought nothing in.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadFailure {
    /// What went wrong.
    pub message: String,
    /// What the load had adapted before it stopped.
    pub report: LoadReport,
    /// Every stamp and level it needs that cannot be read, sorted.
    pub missing: Vec<AssetUUID>,
}

impl LoadFailure {
    /// Creates the failure `message` tells, of a load that adapted nothing and lacks nothing.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            report: LoadReport::default(),
            missing: Vec::new(),
        }
    }

    /// Creates the failure `message` tells, for lack of the stamp or level `id`.
    pub fn of_missing(id: AssetUUID, message: impl Into<String>) -> Self {
        Self {
            missing: vec![id],
            ..Self::new(message)
        }
    }

    /// Returns the failure for lack of all of `missing`, those it does not tell of named too.
    pub(in crate::scene) fn lacking(
        mut self,
        missing: impl IntoIterator<Item = AssetUUID>,
    ) -> Self {
        let missing: Vec<AssetUUID> = missing.into_iter().collect();
        let named = missing.iter().map(AssetUUID::to_string);
        let others: Vec<String> = named.filter(|id| !self.message.contains(id)).collect();
        if !others.is_empty() {
            self.message = format!("{}; missing too: {}", self.message, others.join(", "));
        }
        self.missing = missing;
        self
    }
}

impl std::fmt::Display for LoadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LoadFailure {}
