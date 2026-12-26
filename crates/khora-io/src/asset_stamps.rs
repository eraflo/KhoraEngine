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

//! The stamps of a project, read through its asset service.

use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_data::scene::{SceneRecord, StampSource};

use crate::asset::AssetService;
use crate::serialization::read_stamp;

/// The stamps of a project, read through its [`AssetService`].
///
/// A stamp is the `.kstamp` its asset id names, decoded once and kept until
/// the service invalidates it.
pub struct AssetStamps {
    assets: Arc<Mutex<AssetService>>,
}

impl AssetStamps {
    /// Reads stamps through `assets`.
    pub fn new(assets: Arc<Mutex<AssetService>>) -> Self {
        Self { assets }
    }
}

impl StampSource for AssetStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        let mut assets = self
            .assets
            .lock()
            .map_err(|_| "the asset service is poisoned".to_owned())?;
        read_stamp(&mut assets, id)
    }
}
