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

//! CRPECS, the Chunked Relational Page ECS: the engine's entity-component storage.
//!
//! The entry point is the [`World`]. See the book: concepts/ecs.md, "Why a custom ECS".

mod bitset;
mod bundle;
mod columns;
pub mod component;
mod component_types;
mod components;
mod domain_locations;
mod entity;
mod entity_store;
pub mod layout;
mod loose;
pub mod maintenance;
mod observer;
pub(crate) mod packed;
mod pages;
mod query;
mod shared;
pub mod system;
pub mod systems;
mod world;
mod world_ext;

pub use bitset::DomainBitset;
pub use bundle::ComponentBundle;
pub use columns::column_ops::{ColumnOps, ColumnSnapshot, FieldWriteError};
pub use columns::mut_guard::Mut;
pub use columns::page_column::PageColumn;
pub use columns::soa;
pub use columns::tick::{ColumnTicks, Observer, Tick, QUIET_ROW_TICKS};
pub use component::Component;
pub use component_types::check::{check_all, FieldProblem};
pub use component_types::component_key::{ColumnMap, ComponentKey, KeyHasher};
pub use component_types::component_registry::*;
pub use component_types::entity_check_registration::EntityCheckRegistration;
pub use component_types::entity_problem::EntityProblem;
pub use component_types::role::{check_roles, registered_roles, Role, ServesUnknownFamily};
pub use component_types::script_role::ScriptRole;
pub use components::*;
pub use entity::*;
pub(crate) use loose::{LooseRows, RowsBuilder};
pub use maintenance::EcsMaintenance;
pub use packed::{FieldError, FieldKind, LayoutError, PackedField, PackedLayout};
pub use pages::new_rows::NewRows;
pub use pages::page::*;
pub use query::*;
pub use soa::{FieldSoaColumn, SoaLayout};
pub use system::{DataSystemRegistration, SystemContext, TickPhase};
pub use world::*;
pub use world_ext::{entities_with_all_tags, entities_with_any_tag, entities_with_tag};

#[cfg(test)]
mod tests;
