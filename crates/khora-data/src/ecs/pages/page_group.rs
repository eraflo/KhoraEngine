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

//! Whose rows a page holds.

use khora_core::ecs::ZoneId;

/// Whose rows a page holds. An entity's metadata says its zone; the page only its layout.
///
/// See the book: concepts/ecs.md, "Pages".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PageGroup {
    /// The rows of the entities of no zone.
    Game,
    /// The rows of every zone that has too few of the signature for a page of its own.
    Shared,
    /// The rows of one zone.
    Own(ZoneId),
}
