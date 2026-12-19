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

//! [`Holder`]: what holds a copy the eviction may free.

use khora_core::asset::AssetKind;

/// What holds a copy the eviction may free: a residency's device copies, or the CPU store of a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Holder {
    /// The device copies of a residency, by its name.
    Copies(&'static str),
    /// The CPU copies the asset store holds of a kind.
    Store(AssetKind),
}
