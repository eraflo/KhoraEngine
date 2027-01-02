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

//! What a load is tied to outside itself.

use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::elsewhere::Elsewhere;

/// What a load is tied to outside itself: nothing, for most.
#[derive(Default)]
pub(in crate::scene) struct Ties<'t> {
    /// The entities that land under an id held back before the load.
    pub(in crate::scene) given: HashMap<PersistentId, EntityId>,
    /// Who its values may name that it does not bring: no one without it.
    pub(in crate::scene) elsewhere: Option<&'t Elsewhere<'t>>,
}
