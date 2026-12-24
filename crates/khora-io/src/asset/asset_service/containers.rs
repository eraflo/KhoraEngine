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

//! The container files: the opened values, the parts served and the files read.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;

/// What is known of each container file, by its uuid; each kind is forgotten on its own.
#[derive(Default)]
pub(in crate::asset) struct Containers {
    /// The opened value of each open file, shared by the parts extracted from it.
    opened: HashMap<AssetUUID, Arc<dyn Any + Send + Sync>>,
    /// The parts served from each file, closed or not, until they are forgotten.
    ///
    /// A change of the file announces each, even one a new index dropped or
    /// whose file failed to open again.
    parts: HashMap<AssetUUID, HashSet<AssetUUID>>,
    /// The files, by asset key, each file reads besides its own, closed or not.
    ///
    /// A change to one is a change to the file reading it.
    reads: HashMap<AssetUUID, Vec<String>>,
}

impl Containers {
    /// Returns the opened value of `file`, if it is open.
    pub(in crate::asset) fn opened(&self, file: &AssetUUID) -> Option<Arc<dyn Any + Send + Sync>> {
        self.opened.get(file).cloned()
    }

    /// Keeps `file` open as `opened`, and records the files it `reads`.
    pub(in crate::asset) fn keep_open(
        &mut self,
        file: AssetUUID,
        opened: Arc<dyn Any + Send + Sync>,
        reads: Vec<String>,
    ) {
        self.record_reads(file, reads);
        self.opened.insert(file, opened);
    }

    /// Closes `file`; returns whether it was open. Its parts and reads stay.
    pub(in crate::asset) fn close(&mut self, file: &AssetUUID) -> bool {
        self.opened.remove(file).is_some()
    }

    /// Records the files `file` reads besides its own, in place of the former ones.
    pub(in crate::asset) fn record_reads(&mut self, file: AssetUUID, reads: Vec<String>) {
        self.reads.insert(file, reads);
    }

    /// Returns the files reading a path `names` accepts, open or not.
    pub(in crate::asset) fn reading(&self, names: impl Fn(&str) -> bool) -> Vec<AssetUUID> {
        (self.reads.iter())
            .filter(|(_, reads)| reads.iter().any(|path| names(path)))
            .map(|(file, _)| *file)
            .collect()
    }

    /// Records that `part` was served from `file`.
    pub(in crate::asset) fn serve_part(&mut self, file: AssetUUID, part: AssetUUID) {
        self.parts.entry(file).or_default().insert(part);
    }

    /// Returns the parts served from `file`.
    pub(in crate::asset) fn parts(&self, file: &AssetUUID) -> impl Iterator<Item = &AssetUUID> {
        self.parts.get(file).into_iter().flatten()
    }

    /// Returns the file `part` was served from.
    pub(in crate::asset) fn holding(&self, part: &AssetUUID) -> Option<AssetUUID> {
        (self.parts.iter())
            .find(|(_, parts)| parts.contains(part))
            .map(|(file, _)| *file)
    }

    /// Forgets `part`, of which the engine holds no copy; its file stays open if it was.
    pub(in crate::asset) fn forget_part(&mut self, part: &AssetUUID) {
        self.parts.retain(|_, parts| {
            parts.remove(part);
            !parts.is_empty()
        });
    }
}
