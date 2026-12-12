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

//! [`Making`]: how one run of the residency runner makes the copies it decides on.

use khora_core::asset::AssetUUID;
use khora_core::residency::Residency;

use super::{MadeWith, RequestHold};

/// How a run makes the copies it decides on.
pub(super) enum Making<'m, 't, R: Residency> {
    /// On the frame, on the residency's target.
    OnFrame(&'m mut R::Target<'t>),
    /// Off the frame: each is filed for its device's kind of work.
    ///
    /// The filing returns `false` when the copy was refused; its hold keeps
    /// what the copy is made with until it lands, and a derived form names
    /// the base copy it is made on.
    Filed(&'m dyn Fn(AssetUUID, u64, MadeWith, RequestHold, Option<AssetUUID>) -> bool),
}
