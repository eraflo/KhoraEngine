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

//! Why a value made in code was not added to a world's asset store.

use std::fmt;

use khora_core::asset::AssetKind;

use crate::UnregisteredReason;

/// Why [`GameWorld::add_asset`](crate::GameWorld::add_asset) stored nothing: no registration stores the value.
///
/// A kind's values are bound to their Rust type by
/// `inventory::submit!(AssetValueRegistration::of::<A>())`; a value of a kind
/// with no such binding, or bound to another type, could be stored but never
/// freed. The [`reason`](Self::reason) says which, and the message what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnregisteredAsset {
    /// The kind of the value refused.
    pub kind: AssetKind,
    /// The Rust type of the value refused.
    pub value: &'static str,
    /// Why no registration stores it.
    pub reason: UnregisteredReason,
}

impl fmt::Display for UnregisteredAsset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.reason {
            UnregisteredReason::NotRegistered => write!(
                f,
                "no stored value of kind `{}` is registered: register it with \
                 `AssetValueRegistration::of::<{}>()`",
                self.kind, self.value
            ),
            UnregisteredReason::OtherType => write!(
                f,
                "`{}` is not the type the values of kind `{}` are registered as: \
                 add a value of that type, or declare a kind of its own for `{}`",
                self.value, self.kind, self.value
            ),
        }
    }
}

impl std::error::Error for UnregisteredAsset {}
