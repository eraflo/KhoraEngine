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

//! From a read record to entities in a world.

pub mod apply;
pub(super) mod bound;
pub(super) mod commit;
pub(super) mod elsewhere;
pub(super) mod lands;
pub mod load_catalog;
pub(super) mod load_failure;
pub(super) mod loaded;
pub mod loading;
pub(super) mod page_plan;
pub(super) mod pages;
pub(super) mod prepared;
pub(super) mod resolver;
pub(super) mod saved_rows;
pub(super) mod staged_declared;
pub(super) mod staged_value;
pub(super) mod ties;
