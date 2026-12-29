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

//! Contains foundational, public-facing types related to the Entity-Component-System.
//!
//! This module provides core data structures like [`entity::EntityId`]. The concrete ECS
//! implementation lives in the `khora-data` crate, which depends on these types.

pub mod domain;
pub mod entity;
pub mod entity_reserver;
pub mod persistent_id;
pub mod reservation_hold;
pub mod zone_id;

pub use domain::SemanticDomain;
pub use entity_reserver::EntityReserver;
pub use persistent_id::PersistentId;
pub use reservation_hold::ReservationHold;
pub use zone_id::ZoneId;
