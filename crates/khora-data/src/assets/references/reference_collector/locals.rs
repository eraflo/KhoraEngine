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

//! [`Locals`], what a reference collector does with the local sources it meets.

use crate::assets::references::LocalPayload;
use crate::assets::AssetStore;

/// What a collector does with the local sources it meets.
pub(super) enum Locals<'o> {
    /// Lists their uuids only.
    Listed,
    /// Builds each into the store when it lacks it.
    Built(&'o AssetStore),
    /// Keeps each as bytes.
    Kept(&'o mut Vec<LocalPayload>),
}

impl Locals<'_> {
    /// Returns the same choice, for a nested value.
    pub(super) fn reborrow(&mut self) -> Locals<'_> {
        match self {
            Locals::Listed => Locals::Listed,
            Locals::Built(store) => Locals::Built(store),
            Locals::Kept(kept) => Locals::Kept(kept),
        }
    }
}
