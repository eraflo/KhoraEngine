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

//! [`OffFrame`]: the copies of a residency filed to be made off the frame.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;

use super::MadeWith;
use crate::residency::runner::RequestsOut;

/// The copies of a residency filed to be made off the frame, until they land.
#[derive(Default)]
pub(crate) struct OffFrame {
    /// The requests out of the runner, each until it lands or is abandoned.
    pub(crate) out: Arc<RequestsOut>,
    /// The copies filed to be made off the frame, each with the source
    /// generation and the dependencies' copies it is made from.
    pub(crate) in_flight: Mutex<HashMap<AssetUUID, (u64, MadeWith)>>,
}
