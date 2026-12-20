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

//! [`Place`], what a drop into the scene makes.

use std::sync::{Arc, Mutex};

use khora_sdk::prelude::ecs::EntityId;
use khora_sdk::GameWorld;

use super::Placement;
use crate::project_vfs::ProjectVfs;

/// A kind's own way to place an asset; returns the entity it made, if any.
pub(crate) type PlaceFn =
    fn(Option<&Arc<Mutex<ProjectVfs>>>, &mut GameWorld, Placement) -> Option<EntityId>;

/// What a drop into the scene makes, at the drop point, under the row in the hierarchy.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Place {
    /// An entity holding a transform, a name and the kind's reference component.
    Spawn,
    /// A linked instance of the prefab.
    Instantiate,
    /// The scene, opened in place of the one shown.
    OpenScene,
    /// What the kind's own function makes.
    Custom(PlaceFn),
}
