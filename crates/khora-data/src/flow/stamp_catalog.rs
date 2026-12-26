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

//! The project's stamp catalog, published for the lanes that spawn.

use std::collections::BTreeSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::Runtime;

use super::{Flow, Selection};
use crate::ecs::{SemanticDomain, World};
use crate::register_flow;
use crate::scene::StampCatalog;

/// The stamps a frame's spawns may name, or `None` when the runtime holds
/// no catalog.
#[derive(Debug, Clone)]
pub struct StampCatalogView {
    /// The catalog's content, shared.
    pub stamps: Option<Arc<BTreeSet<AssetUUID>>>,
}

/// Publishes [`StampCatalogView`], from the runtime's `StampCatalog`.
#[derive(Debug, Default)]
pub struct StampCatalogFlow;

impl Flow for StampCatalogFlow {
    type View = StampCatalogView;
    const DOMAIN: SemanticDomain = SemanticDomain::Script;
    const NAME: &'static str = "stamp_catalog";
    const ROLE: crate::ecs::Role = crate::ecs::Role::Upkeep;

    fn project(&self, _world: &World, _sel: &Selection, runtime: &Runtime) -> Self::View {
        StampCatalogView {
            stamps: runtime
                .resources
                .get::<StampCatalog>()
                .map(StampCatalog::snapshot),
        }
    }
}

register_flow!(StampCatalogFlow);
