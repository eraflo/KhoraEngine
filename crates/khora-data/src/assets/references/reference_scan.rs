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

//! [`ReferenceScan`], how the references of one holder are read.

use khora_core::asset::NamedAsset;
use khora_core::Runtime;

use crate::assets::AssetStore;
use crate::ecs::{ComponentKey, Tick, World};

/// How the references of one holder are read.
pub enum ReferenceScan {
    /// A component: every row of it in a world.
    Component {
        /// Returns the component's key.
        key: fn() -> ComponentKey,
        /// Returns whether the component's saved form can name an asset.
        names_assets: fn() -> bool,
        /// Appends what every row of the component names.
        scan: fn(&World, &mut Vec<NamedAsset>),
        /// Appends what the rows of it one page holds name, by page id.
        scan_page: fn(&World, usize, &mut Vec<NamedAsset>),
        /// Appends what each row written since a tick names, building into
        /// the store each local source it lacks; `Tick(0)` reads every row.
        scan_changed: fn(&World, Tick, &AssetStore, &mut Vec<NamedAsset>),
        /// Appends what each row written since a tick names, building nothing.
        read_changed: fn(&World, Tick, &mut Vec<NamedAsset>),
    },
    /// A resource of the runtime.
    Resource {
        /// Appends what the resource names, nothing when the runtime holds none.
        scan: fn(&Runtime, &mut Vec<NamedAsset>),
        /// Appends what the resource names, building into the store each
        /// local source it lacks; nothing when the runtime holds none.
        scan_building: fn(&Runtime, &AssetStore, &mut Vec<NamedAsset>),
    },
}
