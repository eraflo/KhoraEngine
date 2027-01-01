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

//! Abstraction over asset I/O backends.

use anyhow::Result;
use khora_core::asset::AssetSource;

pub use super::asset_writer::AssetWriter;
use crate::trust::ProjectFile;

/// An asset I/O backend, reading raw bytes from loose files or a pack.
pub trait AssetIo: Send + Sync {
    /// Loads raw bytes from the given asset source.
    ///
    /// One backend serves reads from several threads at once, each returning
    /// exactly its own source's bytes: it shares no cursor between calls.
    ///
    /// # Errors
    ///
    /// When the source is not in this backend or its bytes cannot be read.
    fn load_bytes(&self, source: &AssetSource) -> Result<Vec<u8>>;

    /// Returns the file `source` is read from, which a refusal of its bytes names.
    ///
    /// `None` for a pack entry, a sub-asset, or a backend with no files.
    fn locate(&self, source: &AssetSource) -> Option<std::path::PathBuf> {
        let _ = source;
        None
    }

    /// Returns the bytes of the project's `file`, `None` when it has none or the backend knows no
    /// project.
    ///
    /// # Errors
    ///
    /// When it is there and is refused, or cannot be read.
    fn load_project_file(&self, file: ProjectFile) -> Result<Option<Vec<u8>>> {
        let _ = file;
        Ok(None)
    }
}
