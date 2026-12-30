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

//! The proof that a step passed, kept on disk between two runs of the gate.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::unstable::UnstableTest;

/// The proof that a step passed on one state of the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    /// The step and the state it passed on.
    pub fingerprint: String,
    /// How long the step took.
    pub seconds: f64,
    /// The tests that failed under load and passed alone.
    pub unstable: Vec<UnstableTest>,
}

/// The folder holding the receipts, one TOML file per step.
#[derive(Clone, Debug)]
pub struct Receipts {
    folder: PathBuf,
}

impl Receipts {
    /// Creates the receipts kept in `folder`, which the first write makes.
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Returns the step's receipt, or `None` when it is absent, unreadable or malformed.
    pub fn read(&self, step_id: &str) -> Option<Receipt> {
        toml::from_str(&fs::read_to_string(self.file(step_id)).ok()?).ok()
    }

    /// Writes the step's receipt over the one it had.
    ///
    /// # Errors
    ///
    /// Fails when the folder or the file cannot be written.
    pub fn write(&self, step_id: &str, receipt: &Receipt) -> anyhow::Result<()> {
        fs::create_dir_all(&self.folder)?;
        // Renamed into place: a gate killed here leaves no half receipt.
        let draft = self.folder.join(format!("{step_id}.tmp"));
        fs::write(&draft, toml::to_string(receipt)?)?;
        fs::rename(&draft, self.file(step_id))?;
        Ok(())
    }

    /// Deletes the step's receipt, if it has one.
    ///
    /// # Errors
    ///
    /// Fails when a receipt exists and cannot be deleted.
    pub fn forget(&self, step_id: &str) -> anyhow::Result<()> {
        let file = self.file(step_id);
        match fs::remove_file(&file) {
            Err(error) if file.exists() => Err(error.into()),
            _ => Ok(()),
        }
    }

    fn file(&self, step_id: &str) -> PathBuf {
        self.folder.join(format!("{step_id}.toml"))
    }
}
