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

//! The sources a hot reload puts over the engine's own, and what they leave to
//! recompose.

use std::collections::{HashMap, HashSet};

/// The hot-reload overlays of the pipeline system.
#[derive(Debug, Default)]
pub(super) struct Overlays {
    /// The source laid over each logical path (lib import path or pipeline
    /// name), consulted before the engine's own.
    pub(super) sources: HashMap<String, String>,
    /// Every path overlaid since the last clear, failed ones included, as the
    /// composer may still hold them: what a clear gives back to the engine.
    since_clear: HashSet<String>,
    /// The paths whose source changed and whose dependent pipelines recompose
    /// on the next recompose.
    pub(super) dirty: HashSet<String>,
    /// Whether the composer was rebuilt from the engine's sources: every cached
    /// pipeline then recomposes on the next recompose.
    pub(super) rebuilt: bool,
}

impl Overlays {
    /// Lays `source` over the engine's for `path`, which becomes dirty.
    pub(super) fn set(&mut self, path: &str, source: String) {
        self.sources.insert(path.to_owned(), source);
        self.since_clear.insert(path.to_owned());
        self.dirty.insert(path.to_owned());
    }

    /// Drops every overlay; returns the paths overlaid since the last clear.
    pub(super) fn clear(&mut self) -> HashSet<String> {
        self.sources.clear();
        std::mem::take(&mut self.since_clear)
    }

    /// Records that the composer was rebuilt from the engine's sources, which
    /// gives back every path of `overlaid`.
    pub(super) fn composer_rebuilt(&mut self, overlaid: &HashSet<String>) {
        self.rebuilt = true;
        self.dirty.retain(|path| !overlaid.contains(path));
    }

    /// Takes what is left to recompose: the dirty paths, and whether the
    /// composer was rebuilt; `None` when nothing is.
    pub(super) fn take_dirty(&mut self) -> Option<(Vec<String>, bool)> {
        if self.dirty.is_empty() && !self.rebuilt {
            return None;
        }
        let dirty = self.dirty.drain().collect();
        Some((dirty, std::mem::take(&mut self.rebuilt)))
    }
}
